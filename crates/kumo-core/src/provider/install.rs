//! Whitelisted installation of the CLI runtimes that ACP providers shell out to,
//! plus the credential guidance the SDK-backed providers need.
//!
//! `kumod` runs as a long-lived service, so a missing runtime is a normal state
//! rather than a bug: the catalog reports it as unavailable and the UI offers to
//! install it. Installation is deliberately a closed set — the request body only
//! selects a rail id, and every command string comes from this module, never from
//! the caller.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use kumo_proto::{ProviderInstallKind, ProviderInstallResponse, ProviderSetupStep};

use super::login::setup_step_after_install;
use tokio::process::Command;

use super::resolve_cli_binary;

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
/// CLI dependency (API-key providers, the built-in mock, and the compiled-in
/// Copilot SDK all need nothing installed).
pub fn install_spec(rail_id: &str) -> Option<InstallSpec> {
    match rail_id {
        // `opencode-ai` is the package whose binary exposes both `opencode acp`
        // and `opencode models`, which is what the ACP adapter drives.
        "acp_opencode" => Some(InstallSpec {
            rail_id: "acp_opencode",
            kind: ProviderInstallKind::Automatic,
            binary: "opencode",
            command_display: "npm install -g opencode-ai".to_string(),
            recipe: Some(InstallRecipe::Npm {
                package: "opencode-ai",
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
            command_display: "curl -fsSL https://antigravity.google/cli/install.sh | bash".to_string(),
            recipe: Some(InstallRecipe::OfficialScript {
                url: "https://antigravity.google/cli/install.sh",
                dir_flag: "--dir",
            }),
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
            next_step: setup_step_after_install(&spec.rail_id),
        };
    }

    let Some(recipe) = spec.recipe.clone() else {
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
            next_step: ProviderSetupStep::InstallCli,
        };
    };

    let outcome = match recipe {
        InstallRecipe::Npm { package } => install_via_npm(package).await,
        InstallRecipe::OfficialScript { url, dir_flag } => {
            install_via_official_script(url, dir_flag).await
        }
    };

    let (command_display, combined_output) = match outcome {
        Ok(pair) => pair,
        Err(RunFailure { command, message }) => {
            return ProviderInstallResponse {
                ok: false,
                installed: false,
                command: Some(command.unwrap_or(spec.command_display.clone())),
                output: None,
                detail: None,
                error: Some(message),
                next_step: ProviderSetupStep::InstallCli,
            };
        }
    };

    let tail = tail_chars(combined_output.trim(), OUTPUT_TAIL_LIMIT);

    // The exit code is not authoritative: installers exit non-zero on benign
    // warnings, and a stale shell hash can hide a successful install. Success is
    // defined by the binary resolving.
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
                "The installer finished but `{}` is still not resolvable. Check the installer output.",
                spec.binary
            ))
        },
        next_step: if installed {
            setup_step_after_install(&spec.rail_id)
        } else {
            ProviderSetupStep::InstallCli
        },
    }
}

/// A failure that happened before any installer process produced output.
struct RunFailure {
    command: Option<String>,
    message: String,
}

fn join_output(output: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

async fn install_via_npm(package: &str) -> Result<(String, String), RunFailure> {
    let Some(npm) = resolve_cli_binary("npm") else {
        return Err(RunFailure {
            command: None,
            message: "npm was not found on the daemon's PATH, so the install cannot run here."
                .to_string(),
        });
    };

    let Some(prefix) = npm_install_prefix(&npm) else {
        return Err(RunFailure {
            command: None,
            message: format!("Could not derive an install prefix from {}", npm.display()),
        });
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

    match tokio::time::timeout(INSTALL_TIMEOUT, cmd.output()).await {
        Err(_) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Install timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        }),
        Ok(Err(err)) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Failed to run npm: {err}"),
        }),
        Ok(Ok(output)) => Ok((command_display, join_output(&output))),
    }
}

async fn install_via_official_script(
    url: &'static str,
    dir_flag: &'static str,
) -> Result<(String, String), RunFailure> {
    let Some(bash) = resolve_cli_binary("bash") else {
        return Err(RunFailure {
            command: None,
            message: "bash was not found, so the vendor installer cannot run.".to_string(),
        });
    };
    let target_dir = user_local_bin();
    let command_display = format!("bash <{url}> {dir_flag} {}", target_dir.display());

    // Fetch the vendor script ourselves rather than piping it through a shell, so
    // the exact bytes that will run are written to a file we control and the
    // command line stays argv-only (no shell parsing of remote text).
    let script = match super::shared_client()
        .get(url)
        .timeout(Duration::from_secs(60))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.text().await {
            Ok(text) => text,
            Err(err) => {
                return Err(RunFailure {
                    command: Some(command_display),
                    message: format!("Failed reading the installer script: {err}"),
                });
            }
        },
        Ok(resp) => {
            return Err(RunFailure {
                command: Some(command_display),
                message: format!("Installer download failed with HTTP {}", resp.status()),
            });
        }
        Err(err) => {
            return Err(RunFailure {
                command: Some(command_display),
                message: format!("Installer download failed: {err}"),
            });
        }
    };

    if let Err(err) = std::fs::create_dir_all(&target_dir) {
        return Err(RunFailure {
            command: Some(command_display),
            message: format!("Could not create {}: {err}", target_dir.display()),
        });
    }

    let script_path = std::env::temp_dir().join(format!(
        "kumo-vendor-install-{}.sh",
        std::process::id()
    ));
    if let Err(err) = std::fs::write(&script_path, script) {
        return Err(RunFailure {
            command: Some(command_display),
            message: format!("Could not stage the installer script: {err}"),
        });
    }

    let mut cmd = Command::new(&bash);
    cmd.arg(&script_path)
        .arg(dir_flag)
        .arg(&target_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let result = tokio::time::timeout(INSTALL_TIMEOUT, cmd.output()).await;
    // The script is single-use staging, never a cache.
    let _ = std::fs::remove_file(&script_path);

    match result {
        Err(_) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Installer timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        }),
        Ok(Err(err)) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Failed to run the installer: {err}"),
        }),
        Ok(Ok(output)) => Ok((command_display, join_output(&output))),
    }
}

/// `~/.local/bin`, falling back to the temp directory when there is no `HOME`.
fn user_local_bin() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join(".local").join("bin"),
        None => std::env::temp_dir().join("kumo-local-bin"),
    }
}

/// Directory that receives globally installed binaries for the Node install that
/// owns `npm` — i.e. the parent of the `npm` executable, which is already on the
/// daemon's `PATH`.
fn npm_install_prefix(npm: &Path) -> Option<PathBuf> {
    let bin_dir = npm.parent()?;
    let name = bin_dir.file_name()?.to_str()?;
    if !name.eq_ignore_ascii_case("bin") {
        return None;
    }
    bin_dir.parent().map(Path::to_path_buf)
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
        // API-key providers and the compiled-in Copilot SDK install nothing. The
        // Copilot SDK links its runtime into the binary, so a "install the CLI"
        // action would be meaningless there; it needs credentials instead.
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
    fn both_cli_rails_are_automatic_now() {
        let opencode = install_spec("acp_opencode").unwrap();
        assert_eq!(opencode.kind, ProviderInstallKind::Automatic);
        assert!(matches!(
            opencode.recipe,
            Some(InstallRecipe::Npm {
                package: "opencode-ai"
            })
        ));
        assert_eq!(opencode.binary, "opencode");

        let agy = install_spec("acp_antigravity").unwrap();
        assert_eq!(agy.kind, ProviderInstallKind::Automatic);
        assert!(matches!(
            agy.recipe,
            Some(InstallRecipe::OfficialScript { .. })
        ));
        assert_eq!(agy.binary, "agy");
    }

    #[test]
    fn install_prefix_is_the_parent_of_a_bin_directory() {
        let prefix = npm_install_prefix(Path::new(
            "/home/user/.nvm/versions/node/v22.23.4/bin/npm",
        ));
        assert_eq!(
            prefix.as_deref(),
            Some(Path::new("/home/user/.nvm/versions/node/v22.23.4"))
        );

        // Anything that does not look like `<prefix>/bin/npm` is refused rather
        // than guessed, so a stray binary cannot redirect a global install.
        assert!(npm_install_prefix(Path::new("/usr/local/weird/npm")).is_none());
    }

    #[test]
    fn tail_chars_respects_utf8_boundaries() {
        assert_eq!(tail_chars("kısa", 100), "kısa");
        assert_eq!(tail_chars("ğüşiöç", 3), "iöç");
        assert_eq!(tail_chars("", 10), "");
    }
}
