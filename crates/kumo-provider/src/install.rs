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

use super::resolve_cli_binary;

pub mod job;
mod run;
mod version;
#[cfg(test)]
mod tests;

pub use job::{InstallJobError, InstallJobSnapshot, ProviderInstallManager};
pub use run::install_cli;
pub use version::{latest_cli_version, parse_latest_cli_tag, version_is_newer};

#[cfg(test)]
pub(crate) use run::{clean_output, npm_install_prefix, run_confirmed, tail_chars, upgrade_args};

#[cfg(test)]
#[allow(unused_imports)]
use std::path::Path;

/// Bounded well under the 180 s `/api` request deadline so the caller gets a
/// real JSON error instead of a severed connection.
pub const INSTALL_TIMEOUT: Duration = Duration::from_secs(150);

/// How much trailing stdout/stderr is echoed back to the UI.
const OUTPUT_TAIL_LIMIT: usize = 4_000;

/// How the daemon obtains a provider's runtime dependency.
#[derive(Debug, Clone)]
pub enum InstallRecipe {
    /// `npm install -g --prefix <prefix> <package>`, where the prefix is the Node
    /// installation that owns the `npm` binary (already on the daemon's PATH).
    Npm { package: &'static str },
    /// The vendor's own installer script, downloaded and run with `bash`. The
    /// binary is placed in the given directory.
    OfficialScript {
        url: &'static str,
        /// Directory the vendor installer may override with its `--dir` flag.
        dir_flag: &'static str,
        /// Vendor PowerShell installer (`install.ps1`) used on Windows instead
        /// of the bash script: a `C:\...` path handed to Git Bash/WSL bash
        /// mangles (backslashes eaten), so Windows runs the `.ps1` through
        /// `powershell -File` with no `--dir` argument.
        windows_ps_url: Option<&'static str>,
    },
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
    /// Recipe the daemon runs itself; `None` means manual-only.
    pub recipe: Option<InstallRecipe>,
}

impl InstallSpec {
    pub fn detect(&self) -> Option<PathBuf> {
        resolve_cli_binary(self.binary)
    }

    pub fn is_installed(&self) -> bool {
        self.detect().is_some()
    }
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
            recipe: Some(InstallRecipe::Npm {
                package: "@opencode/cli",
            }),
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
            recipe: Some(InstallRecipe::OfficialScript {
                url: "https://antigravity.google/cli/install.sh",
                dir_flag: "--dir",
                windows_ps_url: Some("https://antigravity.google/cli/install.ps1"),
            }),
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
            recipe: Some(InstallRecipe::Npm {
                package: "command-code",
            }),
        }),
        "cline" => Some(InstallSpec {
            rail_id: "cline",
            kind: ProviderInstallKind::Automatic,
            binary: "cline",
            command_display: "npm install -g cline".to_string(),
            upgrade_command: Some("cline update".to_string()),
            recipe: Some(InstallRecipe::Npm { package: "cline" }),
        }),
        // Claude Code itself installs via winget; the claude-agent-acp
        // adapter ships as a release archive. No existing InstallRecipe
        // extracts archives, so this rail is ManualOnly: the catalog shows
        // the winget command and the status note, and the daemon never
        // invents an archive-extraction step.
        "acp_claude_code" => Some(InstallSpec {
            rail_id: "acp_claude_code",
            kind: ProviderInstallKind::ManualOnly,
            binary: "claude-agent-acp",
            command_display: "winget install Anthropic.ClaudeCode".to_string(),
            upgrade_command: None,
            recipe: None,
        }),
        _ => None,
    }
}
