//! Whitelisted installation of the CLI runtimes that ACP providers shell out to.
//!
//! `kumod` runs as a long-lived service, so a missing `opencode` binary is a
//! normal state rather than a bug: the catalog reports it as unavailable and the
//! UI offers to install it. Installation is deliberately a closed set — the
//! request body only selects a rail id, and every command string comes from this
//! module, never from the caller. No shell is involved, so nothing can be
//! injected into the command line.

use std::process::Stdio;
use std::time::Duration;

use kumo_proto::{ProviderInstallKind, ProviderInstallResponse};
use tokio::process::Command;

use super::resolve_cli_binary;

/// Bounded well under the 180 s `/api` request deadline so the caller gets a
/// real JSON error instead of a severed connection.
pub const INSTALL_TIMEOUT: Duration = Duration::from_secs(150);

/// How much trailing stdout/stderr is echoed back to the UI.
const OUTPUT_TAIL_LIMIT: usize = 4_000;

/// A known installation path for a provider's missing runtime dependency.
#[derive(Debug, Clone)]
pub struct InstallSpec {
    pub kind: ProviderInstallKind,
    /// Binary that must resolve on `PATH` for the provider to become available.
    pub binary: &'static str,
    /// Command shown verbatim in the UI, whether or not the daemon runs it.
    pub command_display: String,
    /// npm package the daemon installs itself; `None` means manual-only.
    pub package: Option<&'static str>,
}

impl InstallSpec {
    pub fn detect(&self) -> Option<std::path::PathBuf> {
        resolve_cli_binary(self.binary)
    }

    pub fn is_installed(&self) -> bool {
        self.detect().is_some()
    }
}

/// The install contract for one catalog rail, or `None` when the provider has no
/// CLI dependency (API-key providers, the built-in mock, and the compiled-in
/// Copilot SDK all need nothing installed).
pub fn install_spec(rail_id: &str) -> Option<InstallSpec> {
    match rail_id {
        // `opencode-ai` is the package whose binary exposes both `opencode acp`
        // and `opencode models`, which is what the ACP adapter drives.
        "acp_opencode" => Some(InstallSpec {
            kind: ProviderInstallKind::Automatic,
            binary: "opencode",
            command_display: "npm install -g opencode-ai".to_string(),
            package: Some("opencode-ai"),
        }),
        // Antigravity ships through its own installer; guessing an unattended
        // command here would be worse than telling the user what to run.
        "acp_antigravity" => Some(InstallSpec {
            kind: ProviderInstallKind::ManualOnly,
            binary: "agy",
            command_display: "Install the Antigravity CLI and make sure `agy` is on PATH".to_string(),
            package: None,
        }),
        _ => None,
    }
}

/// Install a provider's CLI dependency and report whether it became usable.
pub async fn install_cli(spec: &InstallSpec) -> ProviderInstallResponse {
    if let Some(existing) = spec.detect() {
        return ProviderInstallResponse {
            ok: true,
            installed: true,
            command: Some(spec.command_display.clone()),
            output: None,
            detail: Some(format!("Already installed at {}", existing.display())),
            error: None,
        };
    }

    let Some(package) = spec.package else {
        return ProviderInstallResponse {
            ok: false,
            installed: false,
            command: Some(spec.command_display.clone()),
            output: None,
            detail: None,
            error: Some(
                "This provider has no unattended installer; install it manually and reload."
                    .to_string(),
            ),
        };
    };

    let Some(npm) = resolve_cli_binary("npm") else {
        return ProviderInstallResponse {
            ok: false,
            installed: false,
            command: Some(spec.command_display.clone()),
            output: None,
            detail: None,
            error: Some(
                "npm was not found on the daemon's PATH, so the install cannot run here."
                    .to_string(),
            ),
        };
    };

    // Installing into the bin directory that already hosts `npm` keeps the new
    // binary on the daemon's PATH without touching system directories or sudo.
    let Some(prefix) = npm_install_prefix(&npm) else {
        return ProviderInstallResponse {
            ok: false,
            installed: false,
            command: Some(spec.command_display.clone()),
            output: None,
            detail: None,
            error: Some(format!(
                "Could not derive an install prefix from {}",
                npm.display()
            )),
        };
    };

    let command_display = format!(
        "{} install -g --prefix {} {}",
        npm.display(),
        prefix.display(),
        package
    );

    let mut cmd = Command::new(&npm);
    cmd.arg("install")
        .arg("-g")
        .arg("--prefix")
        .arg(&prefix)
        .arg("--no-audit")
        .arg("--no-fund")
        .arg("--loglevel=error")
        .arg(package)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = match tokio::time::timeout(INSTALL_TIMEOUT, cmd.output()).await {
        Err(_) => {
            return ProviderInstallResponse {
                ok: false,
                installed: false,
                command: Some(command_display),
                output: None,
                detail: None,
                error: Some(format!(
                    "Install timed out after {}s.",
                    INSTALL_TIMEOUT.as_secs()
                )),
            };
        }
        Ok(Err(err)) => {
            return ProviderInstallResponse {
                ok: false,
                installed: false,
                command: Some(command_display),
                output: None,
                detail: None,
                error: Some(format!("Failed to run npm: {err}")),
            };
        }
        Ok(Ok(output)) => output,
    };

    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let tail = tail_chars(combined.trim(), OUTPUT_TAIL_LIMIT);

    // The exit code is not authoritative: npm can exit non-zero on a benign
    // warning, and a stale shell hash can hide a successful install. Success is
    // defined by the binary resolving on PATH.
    let detected = spec.detect();
    let installed = detected.is_some();

    ProviderInstallResponse {
        ok: installed,
        installed,
        command: Some(command_display),
        output: if tail.is_empty() { None } else { Some(tail) },
        detail: detected.map(|path| format!("Installed at {}", path.display())),
        error: if installed {
            None
        } else {
            Some(format!(
                "npm {} but `{}` is still not on PATH.",
                if output.status.success() {
                    "succeeded"
                } else {
                    "failed"
                },
                spec.binary
            ))
        },
    }
}

/// Directory that receives globally installed binaries for the Node install that
/// owns `npm` — i.e. the parent of the `npm` executable, which is already on the
/// daemon's `PATH`.
fn npm_install_prefix(npm: &std::path::Path) -> Option<std::path::PathBuf> {
    let bin_dir = npm.parent()?;
    let name = bin_dir.file_name()?.to_str()?;
    if !name.eq_ignore_ascii_case("bin") {
        return None;
    }
    bin_dir.parent().map(std::path::Path::to_path_buf)
}

/// Keep the last `limit` characters, staying on a UTF-8 boundary.
fn tail_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    text.chars().skip(count - limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cli_backed_rails_have_install_specs() {
        assert!(install_spec("acp_opencode").is_some());
        assert!(install_spec("acp_antigravity").is_some());
        // API-key providers and the compiled-in Copilot SDK install nothing.
        for rail in [
            "token_harbor",
            "open_ai_compat",
            "anthropic",
            "copilot_sdk",
            "mock",
            "unknown_rail",
        ] {
            assert!(install_spec(rail).is_none(), "{rail} should have no spec");
        }
    }

    #[test]
    fn opencode_spec_is_automatic_and_antigravity_is_manual() {
        let opencode = install_spec("acp_opencode").unwrap();
        assert_eq!(opencode.kind, ProviderInstallKind::Automatic);
        assert_eq!(opencode.package, Some("opencode-ai"));
        assert_eq!(opencode.binary, "opencode");

        let agy = install_spec("acp_antigravity").unwrap();
        assert_eq!(agy.kind, ProviderInstallKind::ManualOnly);
        assert!(agy.package.is_none());
    }

    #[test]
    fn install_prefix_is_the_parent_of_a_bin_directory() {
        let prefix = npm_install_prefix(std::path::Path::new(
            "/home/user/.nvm/versions/node/v22.23.4/bin/npm",
        ));
        assert_eq!(
            prefix.as_deref(),
            Some(std::path::Path::new(
                "/home/user/.nvm/versions/node/v22.23.4"
            ))
        );

        // Anything that does not look like `<prefix>/bin/npm` is refused rather
        // than guessed, so a stray binary cannot redirect a global install.
        assert!(npm_install_prefix(std::path::Path::new("/usr/local/weird/npm")).is_none());
    }

    #[test]
    fn tail_chars_respects_utf8_boundaries() {
        assert_eq!(tail_chars("kısa", 100), "kısa");
        assert_eq!(tail_chars("ğüşiöç", 3), "iöç");
        assert_eq!(tail_chars("", 10), "");
    }
}
