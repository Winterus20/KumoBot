use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use kumo_proto::{ProviderInstallAction, ProviderInstallResponse, ProviderSetupStep};
use tokio::process::Command;

use crate::auth_probe::cli_version;
use crate::login::setup_step_after_install;
use crate::resolve_cli_binary;

use super::version::version_is_newer;
use super::{InstallRecipe, InstallSpec, INSTALL_TIMEOUT, OUTPUT_TAIL_LIMIT};

/// Install a provider's CLI dependency and report whether it became usable.
///
/// Install keeps the original behaviour (no-op when the binary already
/// resolves). Update runs the CLI's own self-update command when the spec
/// declares one (opencode upgrade), otherwise it reruns the install recipe
/// (npm rails reinstall package@latest; official-script rails rerun the
/// vendor installer). An update against a missing binary falls through to
/// the plain install path, so the endpoint is safe to call in either state.
pub async fn install_cli(
    spec: &InstallSpec,
    action: ProviderInstallAction,
) -> ProviderInstallResponse {
    let is_update = action == ProviderInstallAction::Update;
    let existing = spec.detect();
    let use_upgrade = is_update && existing.is_some() && spec.upgrade_command.is_some();
    let before_version = if existing.is_some() {
        cli_version(spec.binary)
    } else {
        None
    };
    if !is_update {
        if let Some(existing) = &existing {
            return ProviderInstallResponse {
                ok: true,
                installed: true,
                command: Some(spec.command_display.clone()),
                output: None,
                detail: Some(format!("Already installed at {}", existing.display())),
                error: None,
                next_step: setup_step_after_install(spec.rail_id),
            };
        }
    }

    let recipe = spec.recipe.clone();
    if !use_upgrade && recipe.is_none() {
        return ProviderInstallResponse {
            ok: false,
            installed: existing.is_some(),
            command: Some(
                spec.upgrade_command
                    .clone()
                    .unwrap_or_else(|| spec.command_display.clone()),
            ),
            output: None,
            detail: None,
            error: Some(
                "This provider has no unattended installer; install it manually and reload."
                    .to_string(),
            ),
            next_step: if is_update && existing.is_some() {
                setup_step_after_install(spec.rail_id)
            } else {
                ProviderSetupStep::InstallCli
            },
        };
    }

    let outcome = if use_upgrade {
        match &existing {
            Some(binary) => run_binary_upgrade(binary).await,
            None => Err(RunFailure {
                command: None,
                message: "Cannot update a CLI that is not installed.".to_string(),
            }),
        }
    } else {
        match recipe {
            Some(InstallRecipe::Npm { package }) => {
                let effective_package = if is_update {
                    format!("{package}@latest")
                } else {
                    package.to_string()
                };
                install_via_npm(&effective_package)
                    .await
                    .map(|(command, output)| (command, output, true))
            }
            Some(InstallRecipe::OfficialScript { url, dir_flag }) => {
                install_via_official_script(url, dir_flag)
                    .await
                    .map(|(command, output)| (command, output, true))
            }
            None => Err(RunFailure {
                command: spec.upgrade_command.clone(),
                message: "This provider has no unattended update path.".to_string(),
            }),
        }
    };

    let (command_display, combined_output, exited_ok) = match outcome {
        Ok(pair) => pair,
        Err(RunFailure { command, message }) => {
            let still_installed = spec.is_installed();
            return ProviderInstallResponse {
                ok: false,
                installed: still_installed,
                command: Some(command.unwrap_or(spec.command_display.clone())),
                output: None,
                detail: None,
                error: Some(message),
                next_step: if is_update && still_installed {
                    setup_step_after_install(spec.rail_id)
                } else {
                    ProviderSetupStep::InstallCli
                },
            };
        }
    };

    let tail = tail_chars(combined_output.trim(), OUTPUT_TAIL_LIMIT);

    // The exit code is not authoritative for installs: installers exit
    // non-zero on benign warnings, and a stale shell hash can hide a
    // successful install. Success is defined by the binary resolving. For
    // a self-upgrade the exit code counts again -- or the version moving --
    // because the binary resolved before the attempt too.
    let detected = spec.detect();
    let installed = detected.is_some();
    let after_version = if installed {
        cli_version(spec.binary)
    } else {
        None
    };
    let version_increased = matches!(
        (&before_version, &after_version),
        (Some(before), Some(after)) if version_is_newer(before, after)
    );
    let ok = if use_upgrade {
        installed && (exited_ok || version_increased)
    } else {
        installed
    };

    ProviderInstallResponse {
        ok,
        installed,
        command: Some(command_display),
        output: if tail.is_empty() { None } else { Some(tail) },
        detail: detected.as_ref().map(|path| {
            let version_note = after_version
                .as_ref()
                .map(|version| format!(" (version {version})"))
                .unwrap_or_default();
            let verb = if is_update { "Updated" } else { "Installed" };
            format!("{verb} at {}{}", path.display(), version_note)
        }),
        error: if ok {
            None
        } else if is_update {
            Some(format!(
                "The update finished but `{}` did not reach a confirmed updated state. Check the installer output.",
                spec.binary
            ))
        } else {
            Some(format!(
                "The installer finished but `{}` is still not resolvable. Check the installer output.",
                spec.binary
            ))
        },
        next_step: if ok || (is_update && installed) {
            setup_step_after_install(spec.rail_id)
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

/// Run a CLI self-upgrade ([binary, upgrade]) and report whether it exited
/// successfully. The binary auto-detects its own install method, so no
/// package-manager knowledge is needed here.
async fn run_binary_upgrade(binary: &Path) -> Result<(String, String, bool), RunFailure> {
    let command_display = format!("{} upgrade", binary.display());
    let mut cmd = Command::new(binary);
    cmd.arg("upgrade")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    match tokio::time::timeout(INSTALL_TIMEOUT, cmd.output()).await {
        Err(_) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Update timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        }),
        Ok(Err(err)) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Failed to run the upgrade: {err}"),
        }),
        Ok(Ok(output)) => Ok((
            command_display,
            join_output(&output),
            output.status.success(),
        )),
    }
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
    let script = match crate::shared_client()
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

    let script_path =
        std::env::temp_dir().join(format!("kumo-vendor-install-{}.sh", std::process::id()));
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
pub(crate) fn npm_install_prefix(npm: &Path) -> Option<PathBuf> {
    let bin_dir = npm.parent()?;
    let name = bin_dir.file_name()?.to_str()?;
    if !name.eq_ignore_ascii_case("bin") {
        return None;
    }
    bin_dir.parent().map(Path::to_path_buf)
}

/// Keep the last `limit` characters, staying on a UTF-8 boundary.
pub(crate) fn tail_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    text.chars().skip(count - limit).collect()
}
