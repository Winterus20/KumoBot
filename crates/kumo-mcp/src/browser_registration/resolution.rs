//! Resolution half of [`super`](crate::browser_registration): where the
//! profile directory, the Playwright MCP entry point and the browser binary
//! come from.
//!
//! Every resolver here is **fail-closed** and has a pure `_from` core that
//! takes the environment as a parameter, so the search order is testable on
//! any one machine. None of them install anything, and none of them guesses:
//! a missing piece yields the probed locations in one honest line.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use kumo_proto::BrowserProfileKind;
use tracing::warn;

/// Environment override for the Playwright MCP entry point (absolute path to
/// either `.../@playwright/mcp/cli.js` or the npm bin shim).
///
/// Authoritative: when set and non-empty, nothing else is tried. A stale
/// override therefore fails closed instead of silently running a different
/// install than the one the operator pointed at.
///
/// The operator-specified path is trusted as-is: it is **not** signature- or
/// MANIFEST-verified. When a sibling (or ancestor) `MANIFEST.json` with a
/// `version` is present that version is read and shown in the checked/reason
/// line; when none is present acceptance emits one WARN
/// (`unverified override`).
pub const BROWSER_MCP_ENV: &str = "KUMO_PLAYWRIGHT_MCP";

/// Deprecated former name of [`BROWSER_MCP_ENV`].
///
/// Honoured only when [`BROWSER_MCP_ENV`] does not supply a non-empty value
/// (the new name wins); using it emits one WARN line. Kept so deployments
/// still exporting the old variable do not silently lose their override.
pub const LEGACY_BROWSER_MCP_ENV: &str = "KUMO_BROWSER_MCP_CLI";

/// Historical symbol name for [`BROWSER_MCP_ENV`], kept because the server
/// crate imports this constant for its test environment hygiene. Renaming the
/// *symbol* is free; the variable it names is the canonical one above. The
/// deprecated variable itself is [`LEGACY_BROWSER_MCP_ENV`].
pub const BROWSER_MCP_CLI_ENV: &str = BROWSER_MCP_ENV;

/// File name of the install manifest a sibling install must carry.
const MANIFEST_FILE_NAME: &str = "MANIFEST.json";

/// Environment override for the Chrome user data dir used by
/// `BrowserProfileKind::Real` (absolute path).
///
/// Stable Chrome is discovered per platform; this variable is how Chrome
/// Beta, Chromium, Edge and portable installs are addressed.
pub const CHROME_USER_DATA_DIR_ENV: &str = "KUMO_CHROME_USER_DATA_DIR";

/// Environment override for the browser **binary** of the `chrome` channel
/// (absolute path). Portable or non-discoverable Chrome installs point here.
pub const CHROME_BIN_ENV: &str = "KUMO_CHROME_BIN";

/// Environment override selecting the launch channel: `chrome` (default) or
/// `chromium`. Any other value fails closed instead of being ignored.
pub const BROWSER_CHANNEL_ENV: &str = "KUMO_BROWSER_CHANNEL";

/// Pinned Playwright MCP package version under `<home>/tools/`.
pub const PINNED_PLAYWRIGHT_MCP_VERSION: &str = "0.0.87";

/// Directory-name prefix every Playwright MCP install under `<home>/tools/`
/// carries (`playwright-mcp-<version>`).
pub const PLAYWRIGHT_MCP_DIR_PREFIX: &str = "playwright-mcp-";

/// Executable shim names an npm global install puts on `PATH`.
///
/// `mcp-server-playwright` is the canonical bin of `@playwright/mcp`;
/// `playwright-mcp` is accepted because that is the name the package is
/// referenced by in `npx` form. The order is only the *within-directory*
/// probe order (see `find_executable_on_path`); there is no priority
/// between names across different directories.
pub const PLAYWRIGHT_MCP_BIN_NAMES: [&str; 2] = ["mcp-server-playwright", "playwright-mcp"];

/// Executable that runs a Playwright MCP `cli.js`.
pub const BROWSER_MCP_COMMAND: &str = "node";

/// The `PATH` probe name for the interpreter a `cli.js` needs.
const NODE_BIN_NAME: &str = "node";

// ---------------------------------------------------------------------------
// Path layout
// ---------------------------------------------------------------------------

/// `<home>/computer/<bot_id>/browser-profile`: the **isolated** profile dir
/// (`--user-data-dir`). This is also the path a complete bot delete removes,
/// so a `Real` bot never puts its browser data here.
pub fn browser_profile_dir(home: &Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join("browser-profile")
}

/// `<home>/computer/<bot_id>/browser-output` (`--output-dir`).
pub fn browser_output_dir(home: &Path, bot_id: &str) -> PathBuf {
    home.join("computer").join(bot_id).join("browser-output")
}

/// Pinned CLI path under the daemon data home
/// (`<home>/tools/playwright-mcp-0.0.87/node_modules/@playwright/mcp/cli.js`).
pub fn pinned_browser_cli_path(home: &Path) -> PathBuf {
    pinned_install_dir(home).join(packaged_cli_path_segments())
}

/// `<home>/tools/playwright-mcp-<pinned version>`.
fn pinned_install_dir(home: &Path) -> PathBuf {
    home.join("tools")
        .join(format!("playwright-mcp-{PINNED_PLAYWRIGHT_MCP_VERSION}"))
}

/// The `node_modules/@playwright/mcp/cli.js` tail inside one install.
fn packaged_cli_path_segments() -> PathBuf {
    Path::new("node_modules")
        .join("@playwright")
        .join("mcp")
        .join("cli.js")
}

/// Absolute form of `path`, or the input unchanged when the OS cannot
/// absolutize it (never fails the caller).
fn absolute_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The host values the resolvers read, passed in so the rules stay testable.
#[derive(Debug, Clone, Copy, Default)]
struct HostEnv<'a> {
    local_app_data: Option<&'a Path>,
    user_home: Option<&'a Path>,
    program_files: Option<&'a Path>,
    playwright_browsers: Option<&'a OsStr>,
}

/// Which host flavour path rules apply to.
///
/// Explicit instead of `cfg!`-only so the platform rules are testable on any
/// one machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostOs {
    Windows,
    MacOs,
    Linux,
}

fn host_os() -> HostOs {
    if cfg!(windows) {
        HostOs::Windows
    } else if cfg!(target_os = "macos") {
        HostOs::MacOs
    } else {
        // Every other unix (BSD, WSL) follows the Linux layout.
        HostOs::Linux
    }
}

fn host_env<'a>(
    local_app_data: Option<&'a PathBuf>,
    user_home: Option<&'a PathBuf>,
    program_files: Option<&'a PathBuf>,
    playwright_browsers: Option<&'a OsString>,
) -> HostEnv<'a> {
    HostEnv {
        local_app_data: local_app_data.map(PathBuf::as_path),
        user_home: user_home.map(PathBuf::as_path),
        program_files: program_files.map(PathBuf::as_path),
        playwright_browsers: playwright_browsers.map(OsString::as_os_str),
    }
}

// ---------------------------------------------------------------------------
// Entry point resolution
// ---------------------------------------------------------------------------

/// How a resolved entry point is spawned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaywrightMcpProgram {
    /// A node script: `node <cli.js> <args...>`.
    NodeCli(PathBuf),
    /// An executable shim: `<shim> <args...>`.
    Executable(PathBuf),
}

/// Where the entry point was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaywrightMcpOrigin {
    /// [`BROWSER_MCP_ENV`] override.
    EnvOverride,
    /// `<home>/tools/playwright-mcp-<pinned>/...`.
    Pinned,
    /// Another `playwright-mcp-*` install under `<home>/tools/`.
    SiblingVersion,
    /// An executable shim found on `PATH`.
    Path,
}

impl PlaywrightMcpOrigin {
    /// Stable short slug for logs.
    pub fn slug(self) -> &'static str {
        match self {
            Self::EnvOverride => "env",
            Self::Pinned => "pinned",
            Self::SiblingVersion => "sibling",
            Self::Path => "path",
        }
    }
}

/// A resolved Playwright MCP entry point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaywrightMcp {
    pub program: PlaywrightMcpProgram,
    pub origin: PlaywrightMcpOrigin,
}

impl PlaywrightMcp {
    /// The `command` field of [`kumo_proto::McpServerConfig`].
    pub fn command(&self) -> String {
        match &self.program {
            PlaywrightMcpProgram::NodeCli(_) => BROWSER_MCP_COMMAND.to_string(),
            PlaywrightMcpProgram::Executable(path) => path.to_string_lossy().into_owned(),
        }
    }

    /// The path the entry point lives at (`cli.js` or the shim).
    pub fn path(&self) -> &Path {
        match &self.program {
            PlaywrightMcpProgram::NodeCli(path) | PlaywrightMcpProgram::Executable(path) => path,
        }
    }

    /// The args that precede the Playwright MCP flags: the `cli.js` script for
    /// a node entry point, nothing for an executable shim.
    pub fn leading_args(&self) -> Vec<String> {
        match &self.program {
            PlaywrightMcpProgram::NodeCli(cli) => vec![cli.to_string_lossy().into_owned()],
            PlaywrightMcpProgram::Executable(_) => Vec::new(),
        }
    }
}

/// Outcome of [`resolve_playwright_mcp`]. `Missing` is a first-class state:
/// the caller registers nothing and logs [`playwright_mcp_missing_reason`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaywrightMcpLookup {
    Found(PlaywrightMcp),
    Missing {
        /// Every place that was probed, for the WARN line.
        checked: Vec<String>,
    },
}

impl PlaywrightMcpLookup {
    /// The resolved entry point, or `None` when the lookup failed closed.
    pub fn found(&self) -> Option<&PlaywrightMcp> {
        match self {
            Self::Found(mcp) => Some(mcp),
            Self::Missing { .. } => None,
        }
    }
}

/// One-line, honest reason for a failed lookup ("nothing silently degraded").
pub fn playwright_mcp_missing_reason(checked: &[String]) -> String {
    format!("Playwright MCP not found; checked: {}", checked.join(" | "))
}

/// Resolves the Playwright MCP entry point using the live process environment.
///
/// The override is read from [`BROWSER_MCP_ENV`]; only when that supplies no
/// non-empty value is the deprecated [`LEGACY_BROWSER_MCP_ENV`] consulted
/// (with one WARN line).
pub fn resolve_playwright_mcp(home: &Path) -> PlaywrightMcpLookup {
    let env_override = std::env::var(BROWSER_MCP_ENV).ok();
    let legacy_env_override = std::env::var(LEGACY_BROWSER_MCP_ENV).ok();
    let path_var = std::env::var_os("PATH");
    let path_ext = std::env::var_os("PATHEXT");
    resolve_playwright_mcp_from_with_legacy_alias(
        home,
        env_override.as_deref(),
        legacy_env_override.as_deref(),
        path_var.as_deref(),
        path_ext.as_deref(),
    )
}

/// Pure core of [`resolve_playwright_mcp`] without the legacy alias: the
/// environment is passed in so the resolution order is testable without
/// touching the process.
#[cfg(test)]
fn resolve_playwright_mcp_from(
    home: &Path,
    env_override: Option<&str>,
    path_var: Option<&OsStr>,
    path_ext: Option<&OsStr>,
) -> PlaywrightMcpLookup {
    resolve_playwright_mcp_from_with_legacy_alias(home, env_override, None, path_var, path_ext)
}

/// Pure core of [`resolve_playwright_mcp`] including the deprecated alias.
///
/// Priority: a non-empty [`BROWSER_MCP_ENV`] value wins; the legacy variable
/// is only read when the new one supplies nothing, and then exactly one WARN
/// line announces the deprecation. Only existing files count; a node entry
/// point additionally needs `node` on `PATH` (the spawn would otherwise fail
/// after registration, which is the opaque failure mode this resolution
/// exists to prevent).
#[allow(clippy::too_many_arguments)]
fn resolve_playwright_mcp_from_with_legacy_alias(
    home: &Path,
    env_override: Option<&str>,
    legacy_env_override: Option<&str>,
    path_var: Option<&OsStr>,
    path_ext: Option<&OsStr>,
) -> PlaywrightMcpLookup {
    let node = find_executable_on_path(path_var, path_ext, &[NODE_BIN_NAME]);
    let mut checked: Vec<String> = Vec::new();

    // (a) Explicit override: authoritative, never silently bypassed. The new
    // variable wins; the legacy name is the fallback and announces itself.
    let (effective_override, effective_env_name) = match env_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => (Some(value), BROWSER_MCP_ENV),
        None => match legacy_env_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(value) => {
                warn!("KUMO_BROWSER_MCP_CLI is deprecated, use KUMO_PLAYWRIGHT_MCP");
                (Some(value), LEGACY_BROWSER_MCP_ENV)
            }
            None => (None, BROWSER_MCP_ENV),
        },
    };
    checked.push(format!("env {effective_env_name}"));
    if let Some(raw) = effective_override {
        let path = absolute_path(Path::new(raw));
        let manifest_version = sibling_manifest_version(&path);
        if let Some(program) = entry_from_explicit_path(&path, node.as_deref()) {
            // Operator-specified path is trusted as-is; say so honestly. A
            // present MANIFEST version is shown, a missing one is flagged.
            match &manifest_version {
                Some(version) => warn!(
                    path = %path.display(),
                    manifest_version = %version,
                    "operator-specified path is trusted as-is; sibling MANIFEST.json version={version} (not verified against a signature)"
                ),
                None => warn!(
                    path = %path.display(),
                    "unverified override: operator-specified path is trusted as-is (no sibling MANIFEST.json version to show)"
                ),
            }
            return PlaywrightMcpLookup::Found(PlaywrightMcp {
                program,
                origin: PlaywrightMcpOrigin::EnvOverride,
            });
        }
        match &manifest_version {
            Some(version) => checked.push(format!(
                "{effective_env_name}={} (MANIFEST.json version={version})",
                path.display()
            )),
            None => checked.push(format!("{effective_env_name}={}", path.display())),
        }
        if node.is_none() && is_js_script(&path) {
            checked.push(format!("{NODE_BIN_NAME} (PATH)"));
        }
        return PlaywrightMcpLookup::Missing { checked };
    }

    // (b) The pinned install under the daemon data home.
    let pinned = pinned_browser_cli_path(home);
    checked.push(pinned.display().to_string());
    if let Some(cli) = node_cli_if_usable(&pinned, node.as_deref()) {
        return PlaywrightMcpLookup::Found(PlaywrightMcp {
            program: PlaywrightMcpProgram::NodeCli(cli),
            origin: PlaywrightMcpOrigin::Pinned,
        });
    }
    let mut any_cli_present = pinned.is_file();

    // (c) MANIFEST-verified sibling installs under `<home>/tools/` (newest
    // version first). An unverified sibling is rejected, never run, and the
    // fail-closed reason line says the install could not be verified.
    let tools_dir = home.join("tools");
    checked.push(format!(
        "{}*",
        tools_dir.join(PLAYWRIGHT_MCP_DIR_PREFIX).display()
    ));
    let scan = scan_sibling_playwright_installs(&tools_dir);
    any_cli_present = any_cli_present || scan.any_cli_present;
    if scan.saw_unverified {
        checked.push("Playwright MCP install found but could not be verified".to_string());
    }
    for cli in scan.verified_cli_paths {
        if cli.is_file() {
            any_cli_present = true;
        }
        if let Some(cli) = node_cli_if_usable(&cli, node.as_deref()) {
            return PlaywrightMcpLookup::Found(PlaywrightMcp {
                program: PlaywrightMcpProgram::NodeCli(cli),
                origin: PlaywrightMcpOrigin::SiblingVersion,
            });
        }
    }

    // (d) A global npm shim on PATH.
    checked.push(format!("PATH ({})", PLAYWRIGHT_MCP_BIN_NAMES.join(", ")));
    if let Some(shim) = find_executable_on_path(path_var, path_ext, &PLAYWRIGHT_MCP_BIN_NAMES) {
        return PlaywrightMcpLookup::Found(PlaywrightMcp {
            program: PlaywrightMcpProgram::Executable(shim),
            origin: PlaywrightMcpOrigin::Path,
        });
    }

    // A cli.js that exists anywhere (pinned or sibling) but has no
    // interpreter is a node problem, and the WARN must say so instead of
    // implying the package is absent.
    if node.is_none() && any_cli_present {
        checked.push(format!("{NODE_BIN_NAME} (PATH)"));
    }

    PlaywrightMcpLookup::Missing { checked }
}

/// Whether `path` names a JavaScript file (`.js`, any case).
fn is_js_script(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("js"))
}

/// Classifies an explicitly configured path: a `.js` file needs `node`, any
/// other existing file is treated as an executable shim.
fn entry_from_explicit_path(path: &Path, node: Option<&Path>) -> Option<PlaywrightMcpProgram> {
    if !path.is_file() {
        return None;
    }
    if is_js_script(path) {
        node?;
        return Some(PlaywrightMcpProgram::NodeCli(path.to_path_buf()));
    }
    Some(PlaywrightMcpProgram::Executable(path.to_path_buf()))
}

/// A cli.js is only an entry point when the interpreter exists too.
fn node_cli_if_usable(cli: &Path, node: Option<&Path>) -> Option<PathBuf> {
    (node.is_some() && cli.is_file()).then(|| cli.to_path_buf())
}

/// The `version` string of the `MANIFEST.json` at `manifest_path`, when the
/// file exists, parses as JSON, and carries a non-empty string `version`.
fn manifest_version_at(manifest_path: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(manifest_path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    value
        .get("version")?
        .as_str()
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .map(str::to_string)
}

/// The `MANIFEST.json` version belonging to `target`, if one is present.
///
/// Searches `target`'s own directory first (the literal sibling), then a few
/// ancestors, so a packaged `.../node_modules/@playwright/mcp/cli.js` finds
/// the manifest at its install root. This only *reads* a version for the
/// reason line; it verifies nothing (the override is trusted as-is).
fn sibling_manifest_version(target: &Path) -> Option<String> {
    let mut dir = target.parent()?;
    for _ in 0..4 {
        if let Some(version) = manifest_version_at(&dir.join(MANIFEST_FILE_NAME)) {
            return Some(version);
        }
        dir = dir.parent()?;
    }
    None
}

/// Outcome of scanning `<home>/tools/` for sibling installs.
#[derive(Debug, Default)]
struct SiblingScan {
    /// Packaged `cli.js` paths of MANIFEST-verified installs, newest first.
    verified_cli_paths: Vec<PathBuf>,
    /// At least one `playwright-mcp-*` directory was rejected (bad version,
    /// no `MANIFEST.json`, or a `version` that does not match the directory).
    saw_unverified: bool,
    /// At least one `playwright-mcp-*` directory carries a packaged `cli.js`
    /// (verified or not), so a missing interpreter can be named honestly.
    any_cli_present: bool,
}

/// Scans `tools_dir` for `playwright-mcp-*` installs, newest version first.
///
/// A candidate counts only when **both** hold: its directory suffix parses as
/// a fully numeric version, and `<install>/MANIFEST.json` exists with a
/// `version` string equal to that suffix. Anything else — a non-numeric
/// version part, a missing or unreadable manifest, a mismatched version —
/// is rejected (no silent `0` substitution) and reported via
/// [`SiblingScan::saw_unverified`] so the caller fails closed with an honest
/// reason instead of running an unrelated directory that merely shares the
/// prefix. The pinned directory is included here too (callers check it
/// first, via the exact pinned path).
fn scan_sibling_playwright_installs(tools_dir: &Path) -> SiblingScan {
    let mut scan = SiblingScan::default();
    let Ok(entries) = std::fs::read_dir(tools_dir) else {
        return scan;
    };
    let mut versioned: Vec<(Vec<u64>, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let Some(dir_version) = name
            .to_str()
            .and_then(|name| name.strip_prefix(PLAYWRIGHT_MCP_DIR_PREFIX))
        else {
            continue;
        };
        let install_dir = entry.path();
        let cli = install_dir.join(packaged_cli_path_segments());
        if cli.is_file() {
            scan.any_cli_present = true;
        }
        let Some(version) = parse_install_version(dir_version) else {
            scan.saw_unverified = true;
            continue;
        };
        match manifest_version_at(&install_dir.join(MANIFEST_FILE_NAME)) {
            Some(manifest_version) if manifest_version == dir_version => {
                versioned.push((version, cli));
            }
            _ => scan.saw_unverified = true,
        }
    }
    versioned.sort_by(|left, right| right.0.cmp(&left.0));
    scan.verified_cli_paths = versioned.into_iter().map(|(_, path)| path).collect();
    scan
}

/// Fully numeric version key of a `playwright-mcp-<version>` suffix.
///
/// A non-numeric part rejects the candidate (`None`); it is never silently
/// mapped to `0`, which would let an unrelated directory win the ordering.
fn parse_install_version(raw: &str) -> Option<Vec<u64>> {
    if raw.is_empty() {
        return None;
    }
    raw.split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect()
}

/// First file named one of `names` (plus `PATHEXT` extensions on Windows) in
/// the `PATH` list described by `path_var`.
///
/// Probe order: directories in `PATH` order, and within one directory the
/// names in the given order. Directory order therefore dominates name order
/// across directories — a `playwright-mcp` in an earlier directory beats an
/// `mcp-server-playwright` in a later one; there is no cross-directory name
/// priority.
fn find_executable_on_path(
    path_var: Option<&OsStr>,
    path_ext: Option<&OsStr>,
    names: &[&str],
) -> Option<PathBuf> {
    let path_var = path_var?;
    // `PATHEXT` is `;`-separated on Windows and unused elsewhere; the plain
    // name is always probed first so shell shims without an extension count.
    let extensions: Vec<&str> = path_ext
        .and_then(OsStr::to_str)
        .map(|value| value.split(';').filter(|ext| !ext.is_empty()).collect())
        .unwrap_or_default();

    std::env::split_paths(path_var)
        .filter(|dir| !dir.as_os_str().is_empty())
        .find_map(|dir| {
            names.iter().find_map(|name| {
                let direct = dir.join(name);
                if direct.is_file() {
                    return Some(direct);
                }
                extensions.iter().find_map(|ext| {
                    let candidate = dir.join(format!("{name}{ext}"));
                    candidate.is_file().then_some(candidate)
                })
            })
        })
}

// ---------------------------------------------------------------------------
// Browser channel
// ---------------------------------------------------------------------------

/// Which browser binary the clone drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrowserChannel {
    /// The user's installed Google Chrome (`--browser=chrome`). The default,
    /// and the only channel validated on this host (no Chromium was downloaded
    /// for the spike).
    #[default]
    Chrome,
    /// A Playwright-managed Chromium (`--browser=chromium`); usable only when
    /// a browser bundle exists.
    Chromium,
}

impl BrowserChannel {
    /// The `--browser=<value>` flag value.
    pub fn flag(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Chromium => "chromium",
        }
    }

    fn from_config(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "chrome" => Some(Self::Chrome),
            "chromium" => Some(Self::Chromium),
            _ => None,
        }
    }

    /// Stable short slug for logs (identical to the flag value).
    pub fn slug(self) -> &'static str {
        self.flag()
    }
}

/// Why a channel could not be used. Never downgraded to "just try it".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserChannelError {
    /// The configured channel name is not understood.
    Unknown { configured: String },
    /// The channel's binary is absent; every probed path is listed.
    Missing {
        channel: BrowserChannel,
        checked: Vec<PathBuf>,
    },
}

impl BrowserChannelError {
    /// One-line, honest reason for the WARN.
    pub fn reason(&self) -> String {
        match self {
            Self::Unknown { configured } => {
                format!("unknown {BROWSER_CHANNEL_ENV}={configured}; expected chrome or chromium")
            }
            Self::Missing { channel, checked } => format!(
                "{} browser not found; checked: {}",
                channel.slug(),
                if checked.is_empty() {
                    // Never let the reason end in an empty list.
                    "none could be determined".to_string()
                } else {
                    checked
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(" | ")
                }
            ),
        }
    }
}

/// Resolves the launch channel using the live process environment.
pub fn resolve_browser_channel() -> Result<BrowserChannel, BrowserChannelError> {
    let configured = std::env::var(BROWSER_CHANNEL_ENV).ok();
    let chrome_bin = std::env::var(CHROME_BIN_ENV).ok();
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    // Windows hosts often set USERPROFILE without HOME.
    let user_home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let program_files = std::env::var_os("PROGRAMFILES").map(PathBuf::from);
    let playwright_browsers = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH");
    resolve_browser_channel_from(
        host_os(),
        configured.as_deref(),
        chrome_bin.as_deref(),
        host_env(
            local_app_data.as_ref(),
            user_home.as_ref(),
            program_files.as_ref(),
            playwright_browsers.as_ref(),
        ),
    )
}

/// Pure core of [`resolve_browser_channel`].
fn resolve_browser_channel_from(
    os: HostOs,
    configured: Option<&str>,
    chrome_bin: Option<&str>,
    env: HostEnv<'_>,
) -> Result<BrowserChannel, BrowserChannelError> {
    let channel = match configured.map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => {
            BrowserChannel::from_config(raw).ok_or_else(|| BrowserChannelError::Unknown {
                configured: raw.to_string(),
            })?
        }
        None => BrowserChannel::Chrome,
    };

    match channel {
        BrowserChannel::Chrome => {
            // An explicit binary is authoritative: a stale value fails closed.
            if let Some(raw) = chrome_bin.map(str::trim).filter(|value| !value.is_empty()) {
                let path = absolute_path(Path::new(raw));
                if path.is_file() {
                    return Ok(BrowserChannel::Chrome);
                }
                return Err(BrowserChannelError::Missing {
                    channel,
                    checked: vec![path],
                });
            }
            let candidates = chrome_binary_candidates(os, env);
            if candidates.iter().any(|path| path.is_file()) {
                return Ok(BrowserChannel::Chrome);
            }
            Err(BrowserChannelError::Missing {
                channel,
                checked: candidates,
            })
        }
        BrowserChannel::Chromium => {
            let checked = chromium_browser_roots(os, env);
            if checked.iter().any(|root| has_chromium_bundle(root)) {
                return Ok(BrowserChannel::Chromium);
            }
            Err(BrowserChannelError::Missing { channel, checked })
        }
    }
}

/// Chrome binaries Playwright's `chrome` channel accepts, in probe order.
fn chrome_binary_candidates(os: HostOs, env: HostEnv<'_>) -> Vec<PathBuf> {
    match os {
        HostOs::Windows => {
            let mut out = Vec::new();
            if let Some(program_files) = env.program_files {
                out.push(
                    program_files
                        .join("Google")
                        .join("Chrome")
                        .join("Application")
                        .join("chrome.exe"),
                );
            }
            if let Some(local_app_data) = env.local_app_data {
                out.push(
                    local_app_data
                        .join("Google")
                        .join("Chrome")
                        .join("Application")
                        .join("chrome.exe"),
                );
            } else if let Some(user_home) = env.user_home {
                // LOCALAPPDATA first; a USERPROFILE-derived AppData\Local
                // only when LOCALAPPDATA is absent (same fallback as the
                // profile and Chromium roots).
                out.push(
                    user_home
                        .join("AppData")
                        .join("Local")
                        .join("Google")
                        .join("Chrome")
                        .join("Application")
                        .join("chrome.exe"),
                );
            }
            out
        }
        HostOs::MacOs => vec![PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        )],
        HostOs::Linux => vec![
            PathBuf::from("/usr/bin/google-chrome"),
            PathBuf::from("/usr/bin/google-chrome-stable"),
            PathBuf::from("/opt/google/chrome/chrome"),
        ],
    }
}

/// Directories that would hold a Playwright-managed Chromium bundle.
///
/// `PLAYWRIGHT_BROWSERS_PATH` wins when it names a real directory. The value
/// `0` means "bundled inside the package", which this probe cannot see, so it
/// yields no candidate and the failure stays honest rather than guessing.
fn chromium_browser_roots(os: HostOs, env: HostEnv<'_>) -> Vec<PathBuf> {
    if let Some(raw) = env.playwright_browsers {
        let value = raw.to_string_lossy();
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            if trimmed == "0" {
                return Vec::new();
            }
            return vec![PathBuf::from(trimmed)];
        }
    }
    match os {
        HostOs::Windows => {
            // LOCALAPPDATA first; a USERPROFILE-derived AppData\Local only
            // when LOCALAPPDATA is absent.
            let base: Option<PathBuf> = env
                .local_app_data
                .map(Path::to_path_buf)
                .or_else(|| env.user_home.map(|home| home.join("AppData").join("Local")));
            base.map(|dir| dir.join("ms-playwright"))
                .into_iter()
                .collect()
        }
        HostOs::MacOs => env
            .user_home
            .map(|dir| dir.join("Library").join("Caches").join("ms-playwright"))
            .into_iter()
            .collect(),
        HostOs::Linux => env
            .user_home
            .map(|dir| dir.join(".cache").join("ms-playwright"))
            .into_iter()
            .collect(),
    }
}

/// A Playwright browser root holds at least one `chromium-*` bundle.
fn has_chromium_bundle(root: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false)
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("chromium"))
    })
}

// ---------------------------------------------------------------------------
// Profile directory resolution
// ---------------------------------------------------------------------------

/// The profile directory one clone drives, and which kind it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserProfilePlan {
    /// The per-bot directory under `<home>/computer/<bot_id>/browser-profile`.
    Isolated(PathBuf),
    /// The user's own Chrome user data dir.
    Real(PathBuf),
}

impl BrowserProfilePlan {
    /// The directory the clone drives: the per-bot dir for `Isolated`, the
    /// user's own Chrome user data dir for `Real`.
    pub fn dir(&self) -> &Path {
        match self {
            Self::Isolated(dir) | Self::Real(dir) => dir,
        }
    }

    /// Which kind of profile this plan is.
    pub fn kind(&self) -> BrowserProfileKind {
        match self {
            Self::Isolated(_) => BrowserProfileKind::Isolated,
            Self::Real(_) => BrowserProfileKind::Real,
        }
    }

    /// Whether this is the disposable per-bot profile (as opposed to the
    /// user's real, signed-in Chrome profile).
    pub fn is_isolated(&self) -> bool {
        matches!(self, Self::Isolated(_))
    }
}

/// Why a `Real` profile could not be used. Never downgraded to `Isolated`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserProfileError {
    /// No usable Chrome user data dir; every probed path is listed.
    Missing { checked: Vec<PathBuf> },
    /// A running browser holds the profile lock. Only ever produced on Unix,
    /// where Chromium creates a `SingletonLock` file to probe; Windows has
    /// no lock file (see `profile_lock_path`).
    InUse { path: PathBuf },
}

impl BrowserProfileError {
    /// One-line, honest reason for the WARN.
    pub fn reason(&self) -> String {
        match self {
            Self::Missing { checked } => format!(
                "Chrome user data dir not found for the real browser profile; checked: {}",
                if checked.is_empty() {
                    // Never let the reason end in an empty list.
                    "no <home> could be determined".to_string()
                } else {
                    checked
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(" | ")
                }
            ),
            Self::InUse { path } => format!(
                "real browser profile is locked by a running browser ({}); \
                 close it or switch the bot to the isolated profile",
                path.display()
            ),
        }
    }
}

/// Resolves the directory one bot's clone drives, using the live process
/// environment. `Real` fails closed instead of falling back to isolation.
pub fn resolve_browser_profile(
    home: &Path,
    bot_id: &str,
    kind: BrowserProfileKind,
) -> Result<BrowserProfilePlan, BrowserProfileError> {
    let env_override = std::env::var(CHROME_USER_DATA_DIR_ENV).ok();
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    // Windows hosts often set USERPROFILE without HOME.
    let user_home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let program_files = std::env::var_os("PROGRAMFILES").map(PathBuf::from);
    resolve_browser_profile_from(
        home,
        bot_id,
        kind,
        env_override.as_deref(),
        host_os(),
        host_env(
            local_app_data.as_ref(),
            user_home.as_ref(),
            program_files.as_ref(),
            None,
        ),
    )
}

/// Pure core of [`resolve_browser_profile`].
fn resolve_browser_profile_from(
    home: &Path,
    bot_id: &str,
    kind: BrowserProfileKind,
    env_override: Option<&str>,
    os: HostOs,
    env: HostEnv<'_>,
) -> Result<BrowserProfilePlan, BrowserProfileError> {
    if kind == BrowserProfileKind::Isolated {
        return Ok(BrowserProfilePlan::Isolated(browser_profile_dir(
            home, bot_id,
        )));
    }

    // An explicit override is authoritative: a stale value fails closed rather
    // than quietly switching to a different Chrome install.
    if let Some(raw) = env_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let path = absolute_path(Path::new(raw));
        if !path.is_dir() {
            return Err(BrowserProfileError::Missing {
                checked: vec![path],
            });
        }
        return real_profile_plan(path, os);
    }

    let candidates = chrome_user_data_candidates(os, env);
    match candidates.iter().find(|dir| dir.is_dir()) {
        Some(dir) => real_profile_plan(dir.clone(), os),
        None => Err(BrowserProfileError::Missing {
            checked: candidates,
        }),
    }
}

/// A found real profile is only usable when no running browser holds it.
fn real_profile_plan(dir: PathBuf, os: HostOs) -> Result<BrowserProfilePlan, BrowserProfileError> {
    if let Some(lock) = profile_lock_path(&dir, os) {
        // `exists()` follows symlinks; Chromium's lock is a symlink whose
        // target contains `hostname-pid`, so probe the link itself too.
        if lock.symlink_metadata().is_ok() || lock.exists() {
            return Err(BrowserProfileError::InUse { path: dir });
        }
    }
    Ok(BrowserProfilePlan::Real(dir))
}

/// Chrome user data dir candidates for the platform, in probe order.
///
/// Only stable Chrome is discovered; other channels are addressed through
/// [`CHROME_USER_DATA_DIR_ENV`].
fn chrome_user_data_candidates(os: HostOs, env: HostEnv<'_>) -> Vec<PathBuf> {
    match os {
        HostOs::Windows => {
            // LOCALAPPDATA first; a USERPROFILE-derived AppData\Local only
            // when LOCALAPPDATA is absent.
            let base: Option<PathBuf> = env
                .local_app_data
                .map(Path::to_path_buf)
                .or_else(|| env.user_home.map(|home| home.join("AppData").join("Local")));
            base.map(|dir| dir.join("Google").join("Chrome").join("User Data"))
                .into_iter()
                .collect()
        }
        HostOs::MacOs => env
            .user_home
            .map(|dir| {
                dir.join("Library")
                    .join("Application Support")
                    .join("Google")
                    .join("Chrome")
            })
            .into_iter()
            .collect(),
        HostOs::Linux => env
            .user_home
            .map(|dir| dir.join(".config").join("google-chrome"))
            .into_iter()
            .collect(),
    }
}

/// Chromium's single-instance lock file, on the platforms that create one.
///
/// On Unix a present lock refuses registration ([`BrowserProfileError::InUse`]).
/// Windows Chromium uses a named mutex instead of a lock file, so there is
/// nothing to probe: there registration is *accepted* with the
/// real-profile WARN, and a launch failure (if Chrome is running) surfaces
/// honestly as a plain browser error on the first tool call. The claim
/// "locked means refused" is therefore Unix-only.
fn profile_lock_path(dir: &Path, os: HostOs) -> Option<PathBuf> {
    match os {
        HostOs::Windows => None,
        HostOs::MacOs | HostOs::Linux => Some(dir.join("SingletonLock")),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    /// `Visit` sink collecting every recorded field as `name=value`.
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

    /// Runs `run` with [`CaptureSubscriber`] installed and returns the
    /// recorded event fields.
    fn capture_events(run: impl FnOnce()) -> Vec<String> {
        let events = Arc::new(Mutex::new(Vec::new()));
        tracing::subscriber::with_default(CaptureSubscriber(events.clone()), run);
        let captured = events.lock().unwrap().clone();
        captured
    }

    fn temp_home(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "kumo_browser_resolution_{label}_{}_{}",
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

    /// A `PATH` value holding exactly `dir`.
    fn path_value(dir: &Path) -> OsString {
        std::env::join_paths([dir]).unwrap()
    }

    /// Writes a file named `name` into `<home>/bin` and returns the `PATH`
    /// value that exposes it, so path lookups never depend on the host PATH.
    fn fake_path_with(home: &Path, name: &str) -> OsString {
        let dir = home.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), "// fake\n").unwrap();
        path_value(&dir)
    }

    /// Creates a sibling install `<home>/tools/playwright-mcp-<version>`
    /// with its packaged `cli.js`; returns the install dir.
    fn write_sibling_install(home: &Path, version: &str) -> PathBuf {
        let install = home.join("tools").join(format!("playwright-mcp-{version}"));
        let cli = install.join(packaged_cli_path_segments());
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, "// sibling\n").unwrap();
        install
    }

    /// Writes `<install>/MANIFEST.json` carrying `version`.
    fn write_manifest(install: &Path, version: &str) {
        std::fs::write(
            install.join(MANIFEST_FILE_NAME),
            format!("{{\"version\": \"{version}\"}}\n"),
        )
        .unwrap();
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
    fn env_override_is_authoritative_and_never_silently_bypassed() {
        let home = temp_home("env_override");
        write_fake_cli(&home);
        let node_path = fake_path_with(&home, "node");

        // A valid override wins over the pinned install.
        let custom = home.join("custom").join("cli.js");
        std::fs::create_dir_all(custom.parent().unwrap()).unwrap();
        std::fs::write(&custom, "// custom\n").unwrap();
        let lookup = resolve_playwright_mcp_from(
            &home,
            Some(&custom.to_string_lossy()),
            Some(node_path.as_os_str()),
            None,
        );
        let found = lookup.found().expect("override resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::EnvOverride);
        assert_eq!(
            found.program,
            PlaywrightMcpProgram::NodeCli(absolute_path(&custom))
        );

        // A stale override fails closed: the pinned install is NOT substituted.
        let missing = home.join("missing").join("cli.js");
        let lookup = resolve_playwright_mcp_from(
            &home,
            Some(&missing.to_string_lossy()),
            Some(node_path.as_os_str()),
            None,
        );
        let PlaywrightMcpLookup::Missing { checked } = &lookup else {
            panic!("stale override must not fall through to the pinned install");
        };
        assert!(
            checked.iter().any(|entry| entry.contains("missing")),
            "the override must appear in the checked list: {checked:?}"
        );
        assert!(lookup.found().is_none());
    }

    #[test]
    fn env_override_executable_is_spawned_directly() {
        let home = temp_home("env_exec");
        let shim = home.join("shims").join("playwright-mcp-shim");
        std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
        std::fs::write(&shim, "// shim\n").unwrap();

        // No `node` on PATH: an executable override does not need one.
        let lookup = resolve_playwright_mcp_from(&home, Some(&shim.to_string_lossy()), None, None);
        let found = lookup.found().expect("executable override resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::EnvOverride);
        assert_eq!(
            found.program,
            PlaywrightMcpProgram::Executable(absolute_path(&shim))
        );
        // The shim is the command and carries no leading script argument.
        assert_eq!(found.command(), absolute_path(&shim).to_string_lossy());
        assert!(found.leading_args().is_empty());
    }

    #[test]
    fn pinned_install_is_used_when_no_override_is_set() {
        let home = temp_home("pinned_resolve");
        let cli = write_fake_cli(&home);
        let node_path = fake_path_with(&home, "node");

        let lookup = resolve_playwright_mcp_from(&home, None, Some(node_path.as_os_str()), None);
        let found = lookup.found().expect("pinned install resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::Pinned);
        assert_eq!(
            found.program,
            PlaywrightMcpProgram::NodeCli(absolute_path(&cli))
        );
    }

    #[test]
    fn sibling_install_newest_version_wins() {
        let home = temp_home("sibling");
        let node_path = fake_path_with(&home, "node");
        for version in ["0.0.9", "0.0.88"] {
            let install = write_sibling_install(&home, version);
            write_manifest(&install, version);
        }

        // No pinned 0.0.87 install: the sibling scan must find 0.0.88, and
        // version compare must be numeric (`0.0.88` > `0.0.9`).
        let lookup = resolve_playwright_mcp_from(&home, None, Some(node_path.as_os_str()), None);
        let found = lookup.found().expect("sibling install resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::SiblingVersion);
        let PlaywrightMcpProgram::NodeCli(cli) = &found.program else {
            panic!("sibling entries are node cli scripts");
        };
        assert!(
            cli.to_string_lossy().contains("playwright-mcp-0.0.88"),
            "newest sibling wins: {}",
            cli.display()
        );
    }

    #[test]
    fn sibling_without_manifest_is_rejected_fail_closed() {
        let home = temp_home("sibling_no_manifest");
        let node_path = fake_path_with(&home, "node");
        // A cli.js exists, but there is no MANIFEST.json: the directory must
        // never be run just because it shares the prefix.
        write_sibling_install(&home, "0.0.99");

        let lookup = resolve_playwright_mcp_from(&home, None, Some(node_path.as_os_str()), None);
        let PlaywrightMcpLookup::Missing { checked } = &lookup else {
            panic!("an unverified sibling must be rejected, got {lookup:?}");
        };
        assert!(lookup.found().is_none());
        assert!(
            checked
                .iter()
                .any(|entry| entry
                    .contains("Playwright MCP install found but could not be verified")),
            "the fail-closed reason must say so: {checked:?}"
        );
        let reason = playwright_mcp_missing_reason(checked);
        assert!(reason.contains("could not be verified"), "{reason}");
    }

    #[test]
    fn sibling_with_mismatched_manifest_version_is_rejected() {
        let home = temp_home("sibling_bad_manifest");
        let node_path = fake_path_with(&home, "node");
        let install = write_sibling_install(&home, "0.0.99");
        // The manifest exists but its version does not match the directory.
        write_manifest(&install, "9.9.9");

        let lookup = resolve_playwright_mcp_from(&home, None, Some(node_path.as_os_str()), None);
        assert!(
            lookup.found().is_none(),
            "a mismatched MANIFEST version must not resolve: {lookup:?}"
        );
    }

    #[test]
    fn sibling_with_matching_manifest_is_accepted() {
        let home = temp_home("sibling_manifest");
        let node_path = fake_path_with(&home, "node");
        let install = write_sibling_install(&home, "0.0.99");
        write_manifest(&install, "0.0.99");

        let lookup = resolve_playwright_mcp_from(&home, None, Some(node_path.as_os_str()), None);
        let found = lookup
            .found()
            .expect("a MANIFEST-verified sibling resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::SiblingVersion);
        let PlaywrightMcpProgram::NodeCli(cli) = &found.program else {
            panic!("sibling entries are node cli scripts");
        };
        assert!(cli.to_string_lossy().contains("playwright-mcp-0.0.99"));
    }

    #[test]
    fn sibling_with_nonnumeric_version_is_excluded() {
        let home = temp_home("sibling_nonnumeric");
        let node_path = fake_path_with(&home, "node");
        // Even a self-consistent MANIFEST cannot save a non-numeric version
        // part: it must be excluded, not silently read as 0.
        let install = write_sibling_install(&home, "0.0.x");
        write_manifest(&install, "0.0.x");

        let lookup = resolve_playwright_mcp_from(&home, None, Some(node_path.as_os_str()), None);
        assert!(
            lookup.found().is_none(),
            "a non-numeric version part excludes the candidate: {lookup:?}"
        );
    }

    #[test]
    fn sibling_cli_without_node_names_node_in_reason() {
        let home = temp_home("sibling_no_node");
        // Only a sibling install exists (no pinned cli.js), verified, but
        // there is no `node` on PATH.
        let install = write_sibling_install(&home, "0.0.99");
        write_manifest(&install, "0.0.99");
        assert!(!pinned_browser_cli_path(&home).is_file());

        let lookup = resolve_playwright_mcp_from(&home, None, None, None);
        let PlaywrightMcpLookup::Missing { checked } = &lookup else {
            panic!("a sibling cli.js without node cannot be spawned");
        };
        assert!(
            checked.iter().any(|entry| entry.starts_with("node")),
            "the reason must name the missing interpreter: {checked:?}"
        );
    }

    #[test]
    fn legacy_env_alias_resolves_and_warns() {
        let home = temp_home("legacy_alias");
        let node_path = fake_path_with(&home, "node");
        let custom = home.join("custom").join("cli.js");
        std::fs::create_dir_all(custom.parent().unwrap()).unwrap();
        std::fs::write(&custom, "// custom\n").unwrap();

        // Legacy name only: resolves via the alias and warns exactly once.
        let mut lookup_holder = None;
        let events = capture_events(|| {
            lookup_holder = Some(resolve_playwright_mcp_from_with_legacy_alias(
                &home,
                None,
                Some(&custom.to_string_lossy()),
                Some(node_path.as_os_str()),
                None,
            ));
        });
        let lookup = lookup_holder.expect("lookup ran");
        let found = lookup.found().expect("legacy alias resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::EnvOverride);
        assert_eq!(
            found.program,
            PlaywrightMcpProgram::NodeCli(absolute_path(&custom))
        );
        let deprecation: Vec<&String> = events
            .iter()
            .filter(|event| {
                event.contains("KUMO_BROWSER_MCP_CLI is deprecated, use KUMO_PLAYWRIGHT_MCP")
            })
            .collect();
        assert_eq!(deprecation.len(), 1, "exactly one WARN line: {events:?}");
        // The unverified-override WARN also fires (no MANIFEST next to cli.js),
        // honestly marking the operator path as trusted-as-is.
        assert!(
            events
                .iter()
                .any(|event| event.contains("unverified override")),
            "unverified override must be flagged: {events:?}"
        );

        // New name wins over the legacy one, with no deprecation WARN.
        let newer = home.join("newer").join("cli.js");
        std::fs::create_dir_all(newer.parent().unwrap()).unwrap();
        std::fs::write(&newer, "// newer\n").unwrap();
        let mut lookup_holder = None;
        let events = capture_events(|| {
            lookup_holder = Some(resolve_playwright_mcp_from_with_legacy_alias(
                &home,
                Some(&newer.to_string_lossy()),
                Some(&custom.to_string_lossy()),
                Some(node_path.as_os_str()),
                None,
            ));
        });
        let bound_lookup = lookup_holder.expect("lookup ran");
        let found = bound_lookup.found().expect("new name resolves");
        assert_eq!(
            found.program,
            PlaywrightMcpProgram::NodeCli(absolute_path(&newer)),
            "KUMO_PLAYWRIGHT_MCP beats KUMO_BROWSER_MCP_CLI"
        );
        assert!(
            !events.iter().any(|event| event.contains("is deprecated")),
            "no deprecation WARN when the new name is used: {events:?}"
        );
    }

    #[test]
    fn legacy_alias_wins_when_new_env_is_empty_and_warns_once() {
        let home = temp_home("legacy_empty_new");
        let node_path = fake_path_with(&home, "node");
        let custom = home.join("custom").join("cli.js");
        std::fs::create_dir_all(custom.parent().unwrap()).unwrap();
        std::fs::write(&custom, "// custom\n").unwrap();

        // New name supplies only whitespace: legacy wins, one deprecation WARN.
        let mut lookup_holder = None;
        let events = capture_events(|| {
            lookup_holder = Some(resolve_playwright_mcp_from_with_legacy_alias(
                &home,
                Some("   "),
                Some(&custom.to_string_lossy()),
                Some(node_path.as_os_str()),
                None,
            ));
        });
        let lookup = lookup_holder.expect("lookup ran");
        let found = lookup.found().expect("legacy alias resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::EnvOverride);
        assert_eq!(
            found.program,
            PlaywrightMcpProgram::NodeCli(absolute_path(&custom))
        );
        let deprecation: Vec<&String> = events
            .iter()
            .filter(|event| {
                event.contains("KUMO_BROWSER_MCP_CLI is deprecated, use KUMO_PLAYWRIGHT_MCP")
            })
            .collect();
        assert_eq!(deprecation.len(), 1, "exactly one WARN line: {events:?}");
    }

    #[test]
    fn empty_new_and_legacy_env_fall_through_to_pinned_without_deprecation_warn() {
        let home = temp_home("alias_both_empty");
        write_fake_cli(&home);
        let node_path = fake_path_with(&home, "node");

        // Both names empty: pinned path wins and no deprecation WARN fires.
        let mut lookup_holder = None;
        let events = capture_events(|| {
            lookup_holder = Some(resolve_playwright_mcp_from_with_legacy_alias(
                &home,
                Some(""),
                Some(""),
                Some(node_path.as_os_str()),
                None,
            ));
        });
        let lookup = lookup_holder.expect("lookup ran");
        let found = lookup.found().expect("pinned install resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::Pinned);
        assert!(
            !events.iter().any(|event| event.contains("is deprecated")),
            "no deprecation WARN when both names are empty: {events:?}"
        );
    }

    #[test]
    fn env_override_with_manifest_warns_once_with_version_on_acceptance() {
        let home = temp_home("override_manifest_accept");
        let node_path = fake_path_with(&home, "node");
        let dir = home.join("custom");
        std::fs::create_dir_all(&dir).unwrap();
        write_manifest(&dir, "1.2.3");
        let cli = dir.join("cli.js");
        std::fs::write(&cli, "// custom\n").unwrap();

        let mut lookup_holder = None;
        let events = capture_events(|| {
            lookup_holder = Some(resolve_playwright_mcp_from(
                &home,
                Some(&cli.to_string_lossy()),
                Some(node_path.as_os_str()),
                None,
            ));
        });
        let lookup = lookup_holder.expect("lookup ran");
        let found = lookup.found().expect("MANIFEST-backed override resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::EnvOverride);
        assert_eq!(
            found.program,
            PlaywrightMcpProgram::NodeCli(absolute_path(&cli))
        );
        let manifest_warns: Vec<&String> = events
            .iter()
            .filter(|event| event.contains("sibling MANIFEST.json version=1.2.3"))
            .collect();
        assert_eq!(
            manifest_warns.len(),
            1,
            "exactly one MANIFEST WARN line: {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|event| event.contains("unverified override")),
            "a MANIFEST-backed override must not warn unverified: {events:?}"
        );
    }

    #[test]
    fn env_override_manifest_version_is_shown_in_the_checked_reason() {
        let home = temp_home("override_manifest");
        let node_path = fake_path_with(&home, "node");
        // The target cli.js is missing (so the checked reason is produced),
        // but a sibling MANIFEST.json exists and its version must be shown.
        let dir = home.join("custom");
        std::fs::create_dir_all(&dir).unwrap();
        write_manifest(&dir, "1.2.3");
        let missing = dir.join("cli.js");

        let lookup = resolve_playwright_mcp_from(
            &home,
            Some(&missing.to_string_lossy()),
            Some(node_path.as_os_str()),
            None,
        );
        let PlaywrightMcpLookup::Missing { checked } = &lookup else {
            panic!("a missing override target must fail closed");
        };
        assert!(
            checked
                .iter()
                .any(|entry| entry.contains("MANIFEST.json version=1.2.3")),
            "the reason line shows the sibling MANIFEST version: {checked:?}"
        );
    }

    #[test]
    fn real_profile_missing_reason_names_undetermined_home() {
        let home = temp_home("real_no_home");
        // Windows with neither LOCALAPPDATA nor any home: the candidate list
        // is empty and the reason must not end in a bare "checked:".
        let err = resolve_browser_profile_from(
            &home,
            "bot_real",
            BrowserProfileKind::Real,
            None,
            HostOs::Windows,
            HostEnv::default(),
        )
        .unwrap_err();
        let BrowserProfileError::Missing { checked } = &err else {
            panic!("absent Chrome must fail closed");
        };
        assert!(checked.is_empty());
        let reason = err.reason();
        assert!(
            reason.contains("no <home> could be determined"),
            "empty candidate list gets an honest tail: {reason}"
        );
        assert!(
            !reason.trim_end().ends_with("checked:"),
            "the reason must not end in an empty list: {reason}"
        );
    }

    #[test]
    fn path_shim_is_the_last_resort() {
        let home = temp_home("path_shim");
        // No env override, no installs under `<home>/tools`.
        let shim_path = fake_path_with(&home, "mcp-server-playwright");

        let lookup = resolve_playwright_mcp_from(
            &home,
            None,
            Some(shim_path.as_os_str()),
            Some(OsStr::new(".CMD;.EXE")),
        );
        let found = lookup.found().expect("PATH shim resolves");
        assert_eq!(found.origin, PlaywrightMcpOrigin::Path);
        assert!(matches!(
            &found.program,
            PlaywrightMcpProgram::Executable(_)
        ));
        assert!(found.command().contains("mcp-server-playwright"));
    }

    #[test]
    fn path_lookup_is_extension_aware() {
        let home = temp_home("pathext");
        let dir = home.join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tool.exe"), "// exe\n").unwrap();
        let path_var = path_value(&dir);

        // Bare name only: not found, because the file is `tool.exe`.
        assert!(find_executable_on_path(Some(path_var.as_os_str()), None, &["tool"]).is_none());
        // With PATHEXT the shell-resolvable name is found. This is a Windows
        // contract: case-insensitive matching of `.EXE` to `tool.exe` only
        // exists there, so the probe stays off on case-sensitive filesystems.
        #[cfg(windows)]
        {
            let found = find_executable_on_path(
                Some(path_var.as_os_str()),
                Some(OsStr::new(".EXE")),
                &["tool"],
            )
            .expect("extension-aware lookup");
            assert_eq!(
                found
                    .file_name()
                    .and_then(OsStr::to_str)
                    .map(str::to_ascii_lowercase),
                Some("tool.exe".to_string()),
                "the PATHEXT match is the file that was written"
            );
        }
        // An empty PATH entry is skipped instead of probing the cwd.
        let empty = OsString::new();
        assert!(find_executable_on_path(
            Some(empty.as_os_str()),
            Some(OsStr::new(".EXE")),
            &["tool"]
        )
        .is_none());
    }

    #[test]
    fn missing_everywhere_fails_closed_with_the_checked_paths() {
        let home = temp_home("missing_cli");
        let lookup = resolve_playwright_mcp_from(&home, None, None, None);
        let PlaywrightMcpLookup::Missing { checked } = &lookup else {
            panic!("empty environment must not resolve anything");
        };
        assert!(lookup.found().is_none());

        let pinned = pinned_browser_cli_path(&home).display().to_string();
        assert!(checked.contains(&pinned), "pinned path listed: {checked:?}");
        assert!(
            checked
                .iter()
                .any(|entry| entry.contains("playwright-mcp-*")),
            "sibling install dir listed: {checked:?}"
        );
        assert!(
            checked.iter().any(|entry| entry.starts_with("PATH")),
            "PATH probe listed: {checked:?}"
        );
        let reason = playwright_mcp_missing_reason(checked);
        assert!(reason.contains("not found"), "{reason}");
        assert!(reason.contains(&pinned), "{reason}");
        assert!(!reason.contains('\n'), "one honest line: {reason}");
    }

    #[test]
    fn node_cli_without_node_fails_closed_and_says_so() {
        let home = temp_home("no_node");
        write_fake_cli(&home); // cli.js exists, interpreter does not

        let lookup = resolve_playwright_mcp_from(&home, None, None, None);
        let PlaywrightMcpLookup::Missing { checked } = &lookup else {
            panic!("a cli.js without node cannot be spawned");
        };
        assert!(
            checked.iter().any(|entry| entry.starts_with("node")),
            "the reason must name the missing interpreter: {checked:?}"
        );
    }

    #[test]
    fn browser_channel_defaults_to_system_chrome() {
        let home = temp_home("channel_chrome");
        let program_files = home.join("program-files");
        let chrome = program_files
            .join("Google")
            .join("Chrome")
            .join("Application")
            .join("chrome.exe");
        std::fs::create_dir_all(chrome.parent().unwrap()).unwrap();
        std::fs::write(&chrome, "// chrome\n").unwrap();

        let env = HostEnv {
            program_files: Some(program_files.as_path()),
            local_app_data: Some(home.as_path()),
            user_home: Some(home.as_path()),
            playwright_browsers: None,
        };
        let channel =
            resolve_browser_channel_from(HostOs::Windows, None, None, env).expect("chrome found");
        assert_eq!(channel, BrowserChannel::Chrome);
        assert_eq!(channel.flag(), "chrome");

        // Nothing installed: fail closed, and the probe order is reported.
        let empty = home.join("nowhere");
        let env = HostEnv {
            program_files: Some(empty.as_path()),
            local_app_data: Some(empty.as_path()),
            user_home: Some(empty.as_path()),
            playwright_browsers: None,
        };
        let err = resolve_browser_channel_from(HostOs::Windows, None, None, env).unwrap_err();
        let BrowserChannelError::Missing { channel, checked } = &err else {
            panic!("a missing Chrome must fail closed");
        };
        assert_eq!(channel, &BrowserChannel::Chrome);
        assert_eq!(checked.len(), 2, "both Windows candidates are listed");
        let reason = err.reason();
        assert!(reason.contains("chrome browser not found"), "{reason}");
        assert!(!reason.contains('\n'), "one honest line: {reason}");

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn chrome_binary_falls_back_to_userprofile_appdata_local_when_localappdata_absent() {
        let home = temp_home("chrome_userprofile_fallback");
        let user_home = home.join("user-home");
        let chrome = user_home
            .join("AppData")
            .join("Local")
            .join("Google")
            .join("Chrome")
            .join("Application")
            .join("chrome.exe");
        std::fs::create_dir_all(chrome.parent().unwrap()).unwrap();
        std::fs::write(&chrome, "// chrome\n").unwrap();

        let env = HostEnv {
            local_app_data: None,
            user_home: Some(user_home.as_path()),
            program_files: None,
            playwright_browsers: None,
        };
        let candidates = chrome_binary_candidates(HostOs::Windows, env);
        assert_eq!(
            candidates,
            vec![chrome.clone()],
            "the USERPROFILE-derived per-user Chrome candidate is probed"
        );
        let channel = resolve_browser_channel_from(HostOs::Windows, None, None, env)
            .expect("per-user Chrome resolves via the fallback");
        assert_eq!(channel, BrowserChannel::Chrome);

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn browser_channel_honours_an_explicit_binary() {
        let home = temp_home("channel_bin");
        let bin = home.join("chrome-custom").join("chrome.exe");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "// portable chrome\n").unwrap();

        let env = HostEnv::default();
        // The override alone is enough: no platform candidate is consulted.
        let channel =
            resolve_browser_channel_from(HostOs::Windows, None, Some(&bin.to_string_lossy()), env)
                .expect("explicit binary resolves");
        assert_eq!(channel, BrowserChannel::Chrome);

        // A stale override fails closed instead of probing further.
        let missing = home.join("gone").join("chrome.exe");
        let err = resolve_browser_channel_from(
            HostOs::Windows,
            None,
            Some(&missing.to_string_lossy()),
            env,
        )
        .unwrap_err();
        let BrowserChannelError::Missing { checked, .. } = &err else {
            panic!("a stale binary override must fail closed");
        };
        assert_eq!(checked, &vec![absolute_path(&missing)]);

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn browser_channel_chromium_needs_a_bundle() {
        let home = temp_home("channel_chromium");
        let root = home.join("ms-playwright");
        std::fs::create_dir_all(&root).unwrap();
        let browsers = root.as_os_str().to_owned();
        let env = HostEnv {
            playwright_browsers: Some(browsers.as_os_str()),
            ..HostEnv::default()
        };

        // Bundle root without a `chromium-*` directory: fail closed.
        let err =
            resolve_browser_channel_from(HostOs::Linux, Some("chromium"), None, env).unwrap_err();
        let BrowserChannelError::Missing { channel, checked } = &err else {
            panic!("a missing Chromium bundle must fail closed");
        };
        assert_eq!(channel, &BrowserChannel::Chromium);
        assert_eq!(checked, &vec![root.clone()]);

        // A bundle directory makes the channel usable.
        std::fs::create_dir_all(root.join("chromium-1234")).unwrap();
        let channel = resolve_browser_channel_from(HostOs::Linux, Some("chromium"), None, env)
            .expect("chromium bundle resolves");
        assert_eq!(channel, BrowserChannel::Chromium);
        assert_eq!(channel.flag(), "chromium");

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn browser_channel_unknown_config_fails_closed() {
        let err =
            resolve_browser_channel_from(HostOs::Windows, Some("safari"), None, HostEnv::default())
                .unwrap_err();
        let BrowserChannelError::Unknown { configured } = &err else {
            panic!("an unknown channel must not be ignored");
        };
        assert_eq!(configured, "safari");
        let reason = err.reason();
        assert!(reason.contains(BROWSER_CHANNEL_ENV), "{reason}");
        assert!(reason.contains("safari"), "{reason}");
    }

    #[test]
    fn isolated_profile_is_the_per_bot_dir_and_two_bots_never_share() {
        let home = temp_home("isolated");
        let env = HostEnv::default();
        let plan = resolve_browser_profile_from(
            &home,
            "bot_a",
            BrowserProfileKind::Isolated,
            None,
            HostOs::Windows,
            env,
        )
        .expect("isolated never fails");
        assert_eq!(plan.kind(), BrowserProfileKind::Isolated);
        assert!(plan.is_isolated());
        assert_eq!(plan.dir(), browser_profile_dir(&home, "bot_a").as_path());

        let other = resolve_browser_profile_from(
            &home,
            "bot_b",
            BrowserProfileKind::Isolated,
            None,
            HostOs::Windows,
            env,
        )
        .unwrap();
        assert_ne!(plan.dir(), other.dir());
    }

    #[test]
    fn chrome_user_data_candidates_are_platform_specific() {
        let local = Path::new("/appdata");
        let user_home = Path::new("/home/user");

        let env = HostEnv {
            local_app_data: Some(local),
            user_home: Some(user_home),
            ..HostEnv::default()
        };
        let windows = chrome_user_data_candidates(HostOs::Windows, env);
        assert_eq!(
            windows,
            vec![local.join("Google").join("Chrome").join("User Data")]
        );

        let macos = chrome_user_data_candidates(HostOs::MacOs, env);
        assert_eq!(
            macos,
            vec![user_home
                .join("Library")
                .join("Application Support")
                .join("Google")
                .join("Chrome")]
        );

        let linux = chrome_user_data_candidates(HostOs::Linux, env);
        assert_eq!(linux, vec![user_home.join(".config").join("google-chrome")]);

        // A missing environment variable yields no candidate for that OS.
        assert!(chrome_user_data_candidates(HostOs::Windows, HostEnv::default()).is_empty());
    }

    #[test]
    fn chrome_user_data_candidates_fall_back_to_userprofile_when_localappdata_absent() {
        let home = temp_home("profile_userprofile_fallback");
        let user_home = home.join("user-home");
        let expected = user_home
            .join("AppData")
            .join("Local")
            .join("Google")
            .join("Chrome")
            .join("User Data");
        std::fs::create_dir_all(&expected).unwrap();

        let env = HostEnv {
            local_app_data: None,
            user_home: Some(user_home.as_path()),
            ..HostEnv::default()
        };
        let windows = chrome_user_data_candidates(HostOs::Windows, env);
        assert_eq!(
            windows,
            vec![expected.clone()],
            "the USERPROFILE-derived AppData\\Local candidate is probed"
        );

        let plan = resolve_browser_profile_from(
            &home,
            "bot_real",
            BrowserProfileKind::Real,
            None,
            HostOs::Windows,
            env,
        )
        .expect("real profile resolves via the fallback");
        assert_eq!(plan.kind(), BrowserProfileKind::Real);
        assert_eq!(plan.dir(), expected.as_path());

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn chromium_roots_fall_back_to_userprofile_when_localappdata_absent() {
        let home = temp_home("chromium_userprofile_fallback");
        let user_home = home.join("user-home");
        let root = user_home
            .join("AppData")
            .join("Local")
            .join("ms-playwright");
        std::fs::create_dir_all(root.join("chromium-1234")).unwrap();

        let env = HostEnv {
            local_app_data: None,
            user_home: Some(user_home.as_path()),
            ..HostEnv::default()
        };
        let roots = chromium_browser_roots(HostOs::Windows, env);
        assert_eq!(
            roots,
            vec![root.clone()],
            "the USERPROFILE-derived ms-playwright root is probed"
        );

        let channel = resolve_browser_channel_from(HostOs::Windows, Some("chromium"), None, env)
            .expect("chromium bundle resolves via the fallback");
        assert_eq!(channel, BrowserChannel::Chromium);

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn real_profile_uses_an_existing_override() {
        let home = temp_home("real_override");
        let real = home.join("chrome-user-data");
        std::fs::create_dir_all(&real).unwrap();

        let plan = resolve_browser_profile_from(
            &home,
            "bot_real",
            BrowserProfileKind::Real,
            Some(&real.to_string_lossy()),
            HostOs::Windows,
            HostEnv::default(),
        )
        .expect("existing override resolves");
        assert_eq!(plan.kind(), BrowserProfileKind::Real);
        assert_eq!(plan.dir(), absolute_path(&real).as_path());
        // The real plan is never the isolated dir a delete could wipe.
        assert_ne!(plan.dir(), browser_profile_dir(&home, "bot_real").as_path());

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn real_profile_fails_closed_when_chrome_is_absent() {
        let home = temp_home("real_missing");
        // Neither the override nor any platform candidate exists.
        let stale = home.join("no-chrome").join("user-data");
        let err = resolve_browser_profile_from(
            &home,
            "bot_real",
            BrowserProfileKind::Real,
            Some(&stale.to_string_lossy()),
            HostOs::Windows,
            HostEnv::default(),
        )
        .unwrap_err();
        let BrowserProfileError::Missing { checked } = &err else {
            panic!("a stale override must not resolve");
        };
        assert_eq!(checked, &vec![absolute_path(&stale)]);

        // No override and no candidate on the platform path either.
        let env = HostEnv {
            user_home: Some(home.as_path()),
            ..HostEnv::default()
        };
        let err = resolve_browser_profile_from(
            &home,
            "bot_real",
            BrowserProfileKind::Real,
            None,
            HostOs::Linux,
            env,
        )
        .unwrap_err();
        let BrowserProfileError::Missing { checked } = &err else {
            panic!("absent Chrome must fail closed");
        };
        assert!(!checked.is_empty(), "the checked candidates are listed");
        let reason = err.reason();
        assert!(reason.contains("not found"), "{reason}");
        assert!(!reason.contains('\n'), "one honest line: {reason}");
        assert!(
            !browser_profile_dir(&home, "bot_real").exists(),
            "failure must not create the isolated dir as a stand-in"
        );
    }

    #[test]
    fn real_profile_lock_is_refused_on_unix_and_unprobeable_on_windows() {
        let home = temp_home("real_lock");
        let real = home.join("chrome-user-data");
        std::fs::create_dir_all(real.join("Default")).unwrap();
        std::fs::write(real.join("SingletonLock"), "host-1234").unwrap();

        for os in [HostOs::Linux, HostOs::MacOs] {
            let err = real_profile_plan(real.clone(), os).unwrap_err();
            let BrowserProfileError::InUse { path } = &err else {
                panic!("a lock file must refuse the profile on {os:?}");
            };
            assert_eq!(path, &real);
            assert!(err.reason().contains("locked"), "{}", err.reason());
        }

        // Windows Chromium keeps no singleton lock file, so the profile is
        // accepted; the launch risk is announced by the registration WARN.
        let plan = real_profile_plan(real.clone(), HostOs::Windows).unwrap();
        assert_eq!(plan.kind(), BrowserProfileKind::Real);

        let _ = std::fs::remove_dir_all(&home);
    }

    /// The pinned path contract, verified against a real data home:
    /// `KUMO_DATA_HOME=<dir containing kumo.db> cargo test -p kumo-mcp --lib \
    ///   pinned_install_contract -- --ignored`
    #[test]
    #[ignore = "manual: needs a real <home>/tools/playwright-mcp-0.0.87 install"]
    fn pinned_install_contract_holds_on_a_real_data_home() {
        let home = PathBuf::from(
            std::env::var("KUMO_DATA_HOME").expect("KUMO_DATA_HOME=<daemon data home>"),
        );

        let lookup = resolve_playwright_mcp(&home);
        let found = lookup.found().expect("the pinned install must resolve");
        assert_eq!(found.origin, PlaywrightMcpOrigin::Pinned);
        assert_eq!(found.path(), pinned_browser_cli_path(&home).as_path());
        assert_eq!(found.command(), "node");

        // The default channel resolves to the user's installed Chrome here.
        let channel = resolve_browser_channel().expect("system Chrome is installed");
        assert_eq!(channel, BrowserChannel::Chrome);

        let plan = resolve_browser_profile(&home, "bot_contract", BrowserProfileKind::Isolated)
            .expect("isolated always resolves");
        assert!(plan.is_isolated());
    }
}
