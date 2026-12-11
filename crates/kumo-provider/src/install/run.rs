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
    clean_output(&format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

/// Turn raw installer subprocess output into displayable log text.
///
/// Installers such as `opencode upgrade` assume a terminal even when piped:
/// they emit ANSI styling/cursor sequences and redraw a spinner with `\r`
/// hundreds of times. Echoed verbatim into the UI that becomes pages of
/// `ESC[999D... Upgrading...` noise, so replay the stream the way a terminal
/// would: strip escape sequences, let `\r` rewind and overwrite the current
/// line, honour erase-in-line (`ESC[K`) and cursor-left (`ESC[...D`), and
/// keep only the final frame of each line. Blank and consecutively repeated
/// lines are dropped -- this text is a short tail shown in the UI, not a log
/// archive.
pub(crate) fn clean_output(raw: &str) -> String {
    fn commit(lines: &mut Vec<String>, buf: &[char]) {
        let line: String = buf.iter().collect();
        let line = line.trim_end();
        if !line.is_empty() && lines.last().map(String::as_str) != Some(line) {
            lines.push(line.to_string());
        }
    }

    let mut lines: Vec<String> = Vec::new();
    let mut buf: Vec<char> = Vec::new();
    let mut cursor = 0usize;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    // CSI: parameter/intermediate bytes (0x20-0x3F) up to a
                    // final byte (0x40-0x7E). Only the cursor/erase finals
                    // below change the line buffer; the rest (colour, cursor
                    // show/hide, ...) are simply dropped.
                    let mut param = String::new();
                    let mut final_byte = None;
                    for ch in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&ch) {
                            final_byte = Some(ch);
                            break;
                        }
                        if ch.is_ascii_digit() {
                            param.push(ch);
                        }
                    }
                    match final_byte {
                        Some('K') => buf.truncate(cursor),
                        Some('J') if param == "2" => {
                            buf.clear();
                            cursor = 0;
                        }
                        Some('D') => {
                            let n = param.parse::<usize>().unwrap_or(1).max(1);
                            cursor = cursor.saturating_sub(n);
                        }
                        Some('C') => {
                            let n = param.parse::<usize>().unwrap_or(1).max(1);
                            cursor = (cursor + n).min(buf.len());
                        }
                        _ => {}
                    }
                }
                Some(']') => {
                    // OSC: runs until BEL or ST (ESC \\).
                    let mut esc = false;
                    for ch in chars.by_ref() {
                        if ch == '\u{7}' || (esc && ch == '\\') {
                            break;
                        }
                        esc = ch == '\u{1b}';
                    }
                }
                Some('P' | 'X' | '^' | '_') => {
                    // DCS/SOS/PM/APC string sequences: run until ST.
                    let mut esc = false;
                    for ch in chars.by_ref() {
                        if esc && ch == '\\' {
                            break;
                        }
                        esc = ch == '\u{1b}';
                    }
                }
                Some('(' | ')' | '*' | '+' | '-' | '.' | '/') => {
                    // Charset designation: ESC + intermediate + one final char.
                    chars.next();
                }
                Some(_) | None => {}
            },
            '\r' => cursor = 0,
            '\n' => {
                commit(&mut lines, &buf);
                buf.clear();
                cursor = 0;
            }
            '\u{8}' => cursor = cursor.saturating_sub(1),
            c if c.is_control() => {}
            c => {
                if cursor < buf.len() {
                    buf[cursor] = c;
                } else {
                    buf.push(c);
                }
                cursor += 1;
            }
        }
    }
    commit(&mut lines, &buf);
    lines.join("\n")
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
