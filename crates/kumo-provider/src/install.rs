//! Whitelisted installation of the CLI runtimes that ACP providers shell out to,
//! plus the credential guidance the SDK-backed providers need.
//!
//! `kumod` runs as a long-lived service, so a missing runtime is a normal state
//! rather than a bug: the catalog reports it as unavailable and the UI offers to
//! install it. Installation is deliberately a closed set — the request body only
//! selects a rail id, and every command string comes from this module, never from
//! the caller.

use std::path::PathBuf;
use std::time::Duration;

use kumo_proto::ProviderInstallKind;
use serde::{Deserialize, Serialize};

use super::resolve_cli_binary;

pub mod job;
mod run;
#[cfg(test)]
mod tests;
mod version;

pub use job::{InstallJobError, InstallJobSnapshot, ProviderInstallManager};
pub use run::install_cli;
pub use version::{latest_cli_version, parse_latest_cli_tag, version_is_newer};

#[cfg(test)]
pub(crate) use run::{
    clean_output, npm_install_prefix, npm_list_contains, npm_uninstall_args, run_confirmed,
    tail_chars, uninstall_confirmed, upgrade_args,
};

// Only the Windows npm-layout tests exercise this helper; importing it on
// Linux would be an unused import there.
#[cfg(all(test, windows))]
pub(crate) use run::npm_install_prefix_in;

#[cfg(test)]
#[allow(unused_imports)]
use std::path::Path;

/// Bounded well under the 180 s `/api` request deadline so the caller gets a
/// real JSON error instead of a severed connection.
pub const INSTALL_TIMEOUT: Duration = Duration::from_secs(150);

/// How much trailing stdout/stderr is echoed back to the UI.
const OUTPUT_TAIL_LIMIT: usize = 4_000;

/// How the daemon obtains a provider's runtime dependency. One step of an
/// install; a rail may need several steps in order (see
/// [`InstallSpec::recipes`]). Owned strings so a recipe round-trips through
/// serde for dry-run plans and tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallRecipe {
    /// `npm install -g --prefix <prefix> <package>`, where the prefix is the Node
    /// installation that owns the `npm` binary (already on the daemon's PATH).
    Npm { package: String },
    /// The vendor's own installer script, downloaded and run with `bash`. The
    /// binary is placed in the given directory.
    OfficialScript {
        url: String,
        /// Directory the vendor installer may override with its `--dir` flag.
        /// Empty means the vendor script takes no target flag and self-targets
        /// its own install directory (grok links ~/.local/bin itself; cursor
        /// symlinks agent/cursor-agent there), so no directory argument is
        /// invented for it.
        dir_flag: String,
        /// Vendor PowerShell installer (`install.ps1`) used on Windows instead
        /// of the bash script: a `C:\...` path handed to Git Bash/WSL bash
        /// mangles (backslashes eaten), so Windows runs the `.ps1` through
        /// `powershell -File` with no `--dir` argument.
        windows_ps_url: Option<String>,
    },
    /// A system package manager, run argv-only (e.g. `winget install --id
    /// Anthropic.ClaudeCode ...`). `display` is the short human-readable
    /// form shown in the UI; `args` is the real unattended command line.
    PackageManager {
        /// Manager binary resolved on the daemon's PATH (e.g. `winget`).
        program: String,
        /// Real argv passed to `program` (unattended flags included).
        args: Vec<String>,
        /// Short display form (e.g. `winget install Anthropic.ClaudeCode`).
        display: String,
    },
    /// A GitHub release archive: download `url`, extract it with a system
    /// extractor (`tar`/`unzip`/`7z` -- no archive crate dependency), and
    /// place the extracted files beside the binary in `~/.local/bin`, which
    /// `resolve_cli_binary` already searches. Sibling files stay together:
    /// the claude-agent-acp archive bundles the `claude` CLI next to the
    /// adapter and the adapter expects them in the same directory.
    GithubArchive {
        /// Full download URL (usually `releases/latest/download/<asset>`).
        url: String,
        /// Archive file name, used only to stage the download on disk.
        asset: String,
    },
}

impl InstallRecipe {
    /// Human-readable one-line form of this step, used in dry-run plans and
    /// multi-step display strings. Pure string work: no I/O, no network.
    pub fn plan_display(&self) -> String {
        match self {
            InstallRecipe::Npm { package } => format!("npm install -g {package}"),
            InstallRecipe::OfficialScript {
                url,
                dir_flag,
                windows_ps_url,
            } => {
                if cfg!(windows) {
                    if let Some(ps_url) = windows_ps_url {
                        return format!("powershell -File <{ps_url}>");
                    }
                }
                if dir_flag.is_empty() {
                    return format!("bash <{url}>");
                }
                format!("bash <{url}> {dir_flag} ~/.local/bin")
            }
            InstallRecipe::PackageManager { display, .. } => display.clone(),
            InstallRecipe::GithubArchive { url, .. } => {
                format!("download {url} and extract into ~/.local/bin")
            }
        }
    }

    /// Human-readable one-line uninstall form of this step (wave 1: npm
    /// rails only). `None` for every non-npm recipe -- there is no
    /// unattended uninstall path to display for them yet.
    pub fn uninstall_plan_display(&self) -> Option<String> {
        match self {
            InstallRecipe::Npm { package } => Some(format!("npm uninstall -g {package}")),
            _ => None,
        }
    }
}

/// A known installation path for a provider's missing runtime dependency.
#[derive(Debug, Clone)]
pub struct InstallSpec {
    pub rail_id: &'static str,
    pub kind: ProviderInstallKind,
    /// Binary that must resolve for the provider to become available.
    pub binary: &'static str,
    /// Command shown verbatim in the UI, whether or not the daemon runs it.
    pub command_display: String,
    /// Human-readable self-update command for an installed CLI (e.g.
    /// `opencode upgrade`, which auto-detects the install method). `None`
    /// means an update reruns the install recipe instead (official-script
    /// rails) and the install command doubles as the update display.
    pub upgrade_command: Option<String>,
    /// Ordered steps the daemon runs itself; empty means manual-only.
    /// Most rails need exactly one step; the Claude rail needs two
    /// (package-manager install of Claude Code, then the adapter archive).
    pub recipes: Vec<InstallRecipe>,
}

impl InstallSpec {
    pub fn detect(&self) -> Option<PathBuf> {
        resolve_cli_binary(self.binary)
    }

    pub fn is_installed(&self) -> bool {
        self.detect().is_some()
    }

    /// The single npm package this spec installs, when wave-1 uninstall
    /// applies: an Automatic spec whose only recipe is one npm package.
    /// The package name comes from the install recipe itself, never from
    /// a second table that could drift away from it.
    pub fn npm_package(&self) -> Option<&str> {
        if self.kind != ProviderInstallKind::Automatic {
            return None;
        }
        match self.recipes.as_slice() {
            [InstallRecipe::Npm { package }] => Some(package),
            _ => None,
        }
    }

    /// Display form of the unattended uninstall command (e.g.
    /// `npm uninstall -g @openai/codex`), mirroring `command_display` /
    /// `upgrade_command`. The daemon derives the real `--prefix` from
    /// its own npm at run time; this text stays prefix-free like the
    /// install display. `None` when no wave-1 uninstall path exists.
    pub fn uninstall_command(&self) -> Option<String> {
        self.npm_package()?;
        self.recipes.first()?.uninstall_plan_display()
    }
}

/// Dry-run install plan for a spec: the display form of every step, in
/// order. Empty for manual-only specs. No I/O and no network -- safe to
/// call while listing the catalog.
pub fn install_plan(spec: &InstallSpec) -> Vec<String> {
    spec.recipes
        .iter()
        .map(InstallRecipe::plan_display)
        .collect()
}

/// Dry-run uninstall plan for a spec: the display form of the unattended
/// removal step, or empty when the spec has none (manual-only and
/// non-npm rails). Mirror of [`install_plan`]; no I/O, no network.
pub fn uninstall_plan(spec: &InstallSpec) -> Vec<String> {
    spec.uninstall_command().into_iter().collect()
}

/// The install contract for one catalog rail, or `None` when the provider has no
/// CLI dependency (API-key providers and the compiled-in
/// Copilot SDK all need nothing installed).
pub fn install_spec(rail_id: &str) -> Option<InstallSpec> {
    match rail_id {
        // `@opencode/cli` is the v2 npm package whose `opencode` binary
        // exposes both `opencode acp` and `opencode models`, which is what
        // the ACP adapter drives. (The v1 `opencode-ai` package is stale.)
        "acp_opencode" => Some(InstallSpec {
            rail_id: "acp_opencode",
            kind: ProviderInstallKind::Automatic,
            binary: "opencode",
            command_display: "npm install -g @opencode/cli".to_string(),
            upgrade_command: Some("opencode upgrade".to_string()),
            recipes: vec![InstallRecipe::Npm {
                package: "@opencode/cli".to_string(),
            }],
        }),
        // Google ships an official installer that verifies the release checksum
        // before writing the binary. It targets `~/.local/bin` by default, which
        // `resolve_cli_binary` already searches even when the daemon's PATH does
        // not carry it.
        "acp_antigravity" => Some(InstallSpec {
            rail_id: "acp_antigravity",
            kind: ProviderInstallKind::Automatic,
            binary: "agy",
            command_display: if cfg!(windows) {
                "irm https://antigravity.google/cli/install.ps1 | iex".to_string()
            } else {
                "curl -fsSL https://antigravity.google/cli/install.sh | bash".to_string()
            },
            // `agy update` is the official self-update (CLI reference);
            // rerunning the vendor installer as the update path broke on
            // Windows (bash path mangling) and reported false success.
            upgrade_command: Some("agy update".to_string()),
            recipes: vec![InstallRecipe::OfficialScript {
                url: "https://antigravity.google/cli/install.sh".to_string(),
                dir_flag: "--dir".to_string(),
                windows_ps_url: Some("https://antigravity.google/cli/install.ps1".to_string()),
            }],
        }),
        // Command Code npm CLI; the ACP spawn tries `command-code` then the
        // Windows alias `cmdc` (see kumo-external command resolution). The
        // install recipe installs the npm package; @latest is shown verbatim
        // while the daemon recipe resolves the current release at run time.
        "acp_commandcode" => Some(InstallSpec {
            rail_id: "acp_commandcode",
            kind: ProviderInstallKind::Automatic,
            binary: "command-code",
            command_display: "npm i -g command-code@latest".to_string(),
            upgrade_command: Some("command-code update".to_string()),
            recipes: vec![InstallRecipe::Npm {
                package: "command-code".to_string(),
            }],
        }),
        // Kilo Code CLI from npm; the binary is `kilo` and ACP is
        // spawned as `kilo acp` (see kumo-external). Windows risk:
        // `kilo acp` stdio `session/prompt` failure recorded in
        // issue #10768 (@kilocode/cli 7.2.x) - not verified live.
        "acp_kilocode" => Some(InstallSpec {
            rail_id: "acp_kilocode",
            kind: ProviderInstallKind::Automatic,
            binary: "kilo",
            command_display: "npm i -g @kilocode/cli".to_string(),
            upgrade_command: Some("kilo upgrade".to_string()),
            recipes: vec![InstallRecipe::Npm {
                package: "@kilocode/cli".to_string(),
            }],
        }),
        "cline" => Some(InstallSpec {
            rail_id: "cline",
            kind: ProviderInstallKind::Automatic,
            binary: "cline",
            command_display: "npm install -g cline".to_string(),
            upgrade_command: Some("cline update".to_string()),
            recipes: vec![InstallRecipe::Npm {
                package: "cline".to_string(),
            }],
        }),
        // Grok Build CLI (xAI): the unified installer is the official path on
        // both platforms. URLs verified 2026-12-12 via direct fetch: x.ai/cli
        // /unified/install.sh returns the real bash installer (HTTP 200, links
        // ~/.local/bin/{grok,agent,agent-host} itself) and x.ai/cli/unified/
        // install.ps1 the real PowerShell installer (HTTP 200, installs into
        // %USERPROFILE%\.grok\bin and prepends it to the user PATH; the
        // storage.googleapis.com copy in the research brief is the fallback
        // mirror of the same 69133-byte script). Neither script takes a --dir
        // flag, so dir_flag stays empty and the daemon passes no target.
        // Update: `grok update` is the official self-update.
        "acp_grok" => Some(InstallSpec {
            rail_id: "acp_grok",
            kind: ProviderInstallKind::Automatic,
            binary: "grok",
            command_display: if cfg!(windows) {
                "irm https://x.ai/cli/unified/install.ps1 | iex".to_string()
            } else {
                "curl -fsSL https://x.ai/cli/unified/install.sh | bash".to_string()
            },
            upgrade_command: Some("grok update".to_string()),
            recipes: vec![InstallRecipe::OfficialScript {
                url: "https://x.ai/cli/unified/install.sh".to_string(),
                dir_flag: String::new(),
                windows_ps_url: Some("https://x.ai/cli/unified/install.ps1".to_string()),
            }],
        }),
        // Cursor CLI: the official installer script on both platforms (URLs
        // verified 2026-12-12 via direct fetch: cursor.com/install returns a
        // real bash installer that symlinks agent + cursor-agent into
        // ~/.local/bin, and cursor.com/install?win32=true the real PowerShell
        // installer into %LOCALAPPDATA%\cursor-agent, prepending it to the
        // user PATH). Neither script takes a --dir flag, so dir_flag stays
        // empty. No self-update subcommand is pinned in the brief, so an
        // update reruns the installer. The ACP binary stays the fixed
        // `cursor-agent` (never the generic `agent` alias).
        "cursor_acp" => Some(InstallSpec {
            rail_id: "cursor_acp",
            kind: ProviderInstallKind::Automatic,
            binary: "cursor-agent",
            command_display: if cfg!(windows) {
                "irm 'https://cursor.com/install?win32=true' | iex".to_string()
            } else {
                "curl -fsSL https://cursor.com/install | bash".to_string()
            },
            upgrade_command: None,
            recipes: vec![InstallRecipe::OfficialScript {
                url: "https://cursor.com/install".to_string(),
                dir_flag: String::new(),
                windows_ps_url: Some("https://cursor.com/install?win32=true".to_string()),
            }],
        }),
        // OpenRouter Ori is INFO-ONLY (2026-12-12 verify brief): Ori has
        // no native ACP stdio server mode, so KumoBot cannot spawn it
        // through the external gate. This spec exists only so the catalog
        // shows the official install command (display) and drives
        // install_state from the `ori` binary probe; recipe stays None
        // (ManualOnly) because the vendor install.ps1 is run by the user
        // themself, never by the daemon.
        "openrouter_ori" => Some(InstallSpec {
            rail_id: "openrouter_ori",
            kind: ProviderInstallKind::ManualOnly,
            binary: "ori",
            command_display: "irm https://openrouter.ai/labs/ori/install.ps1 | iex".to_string(),
            upgrade_command: Some("ori update".to_string()),
            recipes: Vec::new(),
        }),
        // Claude rail, two unattended steps (verified 2026-12-12 against
        // agentclientprotocol/claude-agent-acp release v0.117.1 assets and
        // its README): (1) Claude Code itself via winget -- windows-only;
        // other platforms skip it because the archive bundles a `claude`
        // binary. (2) The adapter release archive, extracted into
        // ~/.local/bin so both bundled files (claude-agent-acp + claude)
        // stay side by side as upstream requires. Asset names per OS/arch
        // from the release asset list: windows-x64/arm64.zip,
        // darwin-x64/arm64.zip, linux-x64/arm64.tar.gz. Update reruns both
        // steps (winget upgrades in place; the archive URL tracks latest).
        "acp_claude_code" => {
            let mut recipes: Vec<InstallRecipe> = Vec::new();
            #[cfg(windows)]
            recipes.push(InstallRecipe::PackageManager {
                program: "winget".to_string(),
                args: [
                    "install",
                    "--id",
                    "Anthropic.ClaudeCode",
                    "-e",
                    "--accept-source-agreements",
                    "--accept-package-agreements",
                ]
                .iter()
                .map(ToString::to_string)
                .collect(),
                display: "winget install Anthropic.ClaudeCode".to_string(),
            });
            let asset = if cfg!(all(windows, target_arch = "aarch64")) {
                Some("claude-agent-acp-windows-arm64.zip")
            } else if cfg!(windows) {
                Some("claude-agent-acp-windows-x64.zip")
            } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
                Some("claude-agent-acp-darwin-arm64.zip")
            } else if cfg!(target_os = "macos") {
                Some("claude-agent-acp-darwin-x64.zip")
            } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
                Some("claude-agent-acp-linux-arm64.tar.gz")
            } else if cfg!(target_os = "linux") {
                Some("claude-agent-acp-linux-x64.tar.gz")
            } else {
                None
            };
            if let Some(asset) = asset {
                recipes.push(InstallRecipe::GithubArchive {
                    url: format!(
                        "https://github.com/agentclientprotocol/claude-agent-acp/releases/latest/download/{asset}"
                    ),
                    asset: asset.to_string(),
                });
            }
            let automatic = !recipes.is_empty();
            let command_display = recipes
                .iter()
                .map(InstallRecipe::plan_display)
                .collect::<Vec<_>>()
                .join(" && ");
            Some(InstallSpec {
                rail_id: "acp_claude_code",
                kind: if automatic {
                    ProviderInstallKind::Automatic
                } else {
                    ProviderInstallKind::ManualOnly
                },
                binary: "claude-agent-acp",
                command_display,
                upgrade_command: None,
                recipes,
            })
        }
        // Codex CLI (app-server rail): the official npm package provides
        // the `codex` binary (`codex app-server` is driven by the
        // kumo-external client, ADR 0006). The vendor install.ps1 script
        // is not an InstallRecipe (OfficialScript runs a vendor shell
        // installer, not a PowerShell-native one), so the npm recipe is
        // the unattended path and install.ps1 stays a manual alternative.
        // Update reruns the recipe (npm @latest).
        "codex_appserver" => Some(InstallSpec {
            rail_id: "codex_appserver",
            kind: ProviderInstallKind::Automatic,
            binary: "codex",
            command_display: "npm install -g @openai/codex".to_string(),
            upgrade_command: None,
            recipes: vec![InstallRecipe::Npm {
                package: "@openai/codex".to_string(),
            }],
        }),
        _ => None,
    }
}
