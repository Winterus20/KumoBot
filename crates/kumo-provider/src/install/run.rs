use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use kumo_proto::{ProviderInstallAction, ProviderInstallResponse, ProviderSetupStep};
use tokio::io::AsyncRead;
use tokio::process::Command;

use crate::auth_probe::cli_version;
use crate::login::setup_step_after_install;
use crate::resolve_cli_binary;

use super::version::version_is_newer;
use super::{InstallRecipe, InstallSpec, INSTALL_TIMEOUT, OUTPUT_TAIL_LIMIT};

/// Shared state for one streaming install run: the bounded cleaned output
/// tail the reader tasks append to, plus the cancellation flag the job
/// manager (or a superseding start) sets to kill the child.
pub(crate) struct StreamingContext {
    pub(crate) tail: Arc<std::sync::Mutex<String>>,
    cancelled: Arc<AtomicBool>,
}

impl StreamingContext {
    pub(crate) fn new() -> Self {
        Self {
            tail: Arc::new(std::sync::Mutex::new(String::new())),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Cancellation handle handed to the job manager session.
    pub(crate) fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancelled)
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub(crate) fn tail_text(&self) -> String {
        self.tail
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Append one already-cleaned log note (a single line) to the tail.
    pub(crate) fn note(&self, line: &str) {
        append_to_tail(&self.tail, line);
    }
}

/// Append cleaned text to the shared tail buffer, keeping only the last
/// [`OUTPUT_TAIL_LIMIT`] characters, stay-on-boundary trimmed, and dropping
/// a repeated final line (installer spinners redraw the same frame).
fn append_to_tail(tail: &Arc<std::sync::Mutex<String>>, cleaned: &str) {
    if cleaned.is_empty() {
        return;
    }
    let Ok(mut guard) = tail.lock() else {
        return;
    };
    if !cleaned.contains('\n') {
        if let Some(last) = guard.lines().last() {
            if last == cleaned {
                return;
            }
        }
    }
    if !guard.is_empty() && !guard.ends_with('\n') {
        guard.push('\n');
    }
    guard.push_str(cleaned);
    if guard.chars().count() > OUTPUT_TAIL_LIMIT {
        let trimmed = tail_chars(&guard, OUTPUT_TAIL_LIMIT);
        *guard = trimmed;
    }
}

/// Install a provider's CLI dependency and report whether it became usable.
///
/// Install keeps the original behaviour (no-op when the binary already
/// resolves). Update runs the CLI's own self-update command when the spec
/// declares one (opencode upgrade), otherwise it reruns the install recipe
/// (npm rails reinstall package@latest; official-script rails rerun the
/// vendor installer). An update against a missing binary falls through to
/// the plain install path, so the endpoint is safe to call in either state.
///
/// This synchronous entry point is the streaming core awaited to
/// completion; the background job manager drives the same core with a
/// shared tail/cancel context so its behaviour cannot drift from this one.
pub async fn install_cli(
    spec: &InstallSpec,
    action: ProviderInstallAction,
) -> ProviderInstallResponse {
    run_install_streaming(spec, action, StreamingContext::new()).await
}

/// The one streaming install core behind both the synchronous endpoint and
/// the background job manager. Reader tasks stream the child's piped
/// stdout/stderr into `ctx`'s bounded tail as it runs; the 150 s timeout
/// and a set cancellation flag both kill the child.
pub(crate) async fn run_install_streaming(
    spec: &InstallSpec,
    action: ProviderInstallAction,
    ctx: StreamingContext,
) -> ProviderInstallResponse {
    let is_update = action == ProviderInstallAction::Update;
    if ctx.is_cancelled() {
        return cancelled_response(spec, is_update, spec.command_display.clone(), &ctx);
    }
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
                session_id: None,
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
            session_id: None,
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

    let prepared = match build_command(spec, recipe, is_update, use_upgrade, &existing, &ctx).await
    {
        Ok(prepared) => prepared,
        Err(RunFailure { command, message }) => {
            return failure_response(spec, is_update, command, message, &ctx);
        }
    };
    let command_display = prepared.display.clone();

    let outcome = spawn_and_stream(prepared, &ctx).await;
    let (exited_ok, tail) = match outcome {
        StreamOutcome::Exited { exited_ok } => (exited_ok, ctx.tail_text()),
        StreamOutcome::Cancelled => {
            return cancelled_response(spec, is_update, command_display, &ctx);
        }
        StreamOutcome::TimedOut(message) => {
            return failure_response(spec, is_update, Some(command_display), message, &ctx);
        }
        StreamOutcome::SpawnFailed(message) => {
            return failure_response(spec, is_update, Some(command_display), message, &ctx);
        }
    };

    let tail = tail_chars(tail.trim(), OUTPUT_TAIL_LIMIT);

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
    let ok = run_confirmed(
        is_update,
        existing.is_some(),
        exited_ok,
        version_increased,
        installed,
    );

    ProviderInstallResponse {
        ok,
        session_id: None,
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

/// Success rule for a finished installer run. Fresh installs are confirmed
/// by the binary resolving afterwards (installers exit non-zero on benign
/// warnings). Updates are different: the binary already resolved before the
/// attempt, so "still installed" proves nothing — an update only counts when
/// the installer exited cleanly or the version actually moved. The recipe
/// rerun update path (no self-upgrade command) needs the same proof as the
/// self-upgrade path; without it a crashed installer reported success.
/// Subcommand arguments of a spec's self-update display command
/// (`"opencode upgrade"` -> `["upgrade"]`, `"agy update"` -> `["update"]`).
/// The first token is the binary name the display string was written with;
/// the detected binary path replaces it at spawn time. A missing or
/// argument-less command falls back to the historical `"upgrade"`.
pub(crate) fn upgrade_args(command: Option<&str>) -> Vec<String> {
    let fallback = || vec!["upgrade".to_string()];
    let Some(command) = command else {
        return fallback();
    };
    let mut tokens = command.split_whitespace();
    let _ = tokens.next();
    let args: Vec<String> = tokens.map(str::to_string).collect();
    if args.is_empty() {
        fallback()
    } else {
        args
    }
}

pub(crate) fn run_confirmed(
    is_update: bool,
    had_existing: bool,
    exited_ok: bool,
    version_increased: bool,
    installed_after: bool,
) -> bool {
    if is_update && had_existing {
        installed_after && (exited_ok || version_increased)
    } else {
        installed_after
    }
}

fn tail_output(ctx: &StreamingContext) -> Option<String> {
    let tail = ctx.tail_text();
    let tail = tail.trim();
    if tail.is_empty() {
        None
    } else {
        Some(tail.to_string())
    }
}

fn cancelled_response(
    spec: &InstallSpec,
    is_update: bool,
    command: String,
    ctx: &StreamingContext,
) -> ProviderInstallResponse {
    let still_installed = spec.is_installed();
    ProviderInstallResponse {
        ok: false,
        session_id: None,
        installed: still_installed,
        command: Some(command),
        output: tail_output(ctx),
        detail: None,
        error: Some("Install cancelled.".to_string()),
        next_step: if is_update && still_installed {
            setup_step_after_install(spec.rail_id)
        } else {
            ProviderSetupStep::InstallCli
        },
    }
}

fn failure_response(
    spec: &InstallSpec,
    is_update: bool,
    command: Option<String>,
    message: String,
    ctx: &StreamingContext,
) -> ProviderInstallResponse {
    let still_installed = spec.is_installed();
    ProviderInstallResponse {
        ok: false,
        session_id: None,
        installed: still_installed,
        command: Some(command.unwrap_or_else(|| spec.command_display.clone())),
        output: tail_output(ctx),
        detail: None,
        error: Some(message),
        next_step: if is_update && still_installed {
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

/// A fully-built installer command, ready to spawn with piped stdio.
struct PreparedCommand {
    command: Command,
    display: String,
    timeout_message: String,
    spawn_error_prefix: &'static str,
    /// Staged vendor-installer script to delete after the run.
    cleanup_path: Option<PathBuf>,
}

async fn build_command(
    spec: &InstallSpec,
    recipe: Option<InstallRecipe>,
    is_update: bool,
    use_upgrade: bool,
    existing: &Option<PathBuf>,
    ctx: &StreamingContext,
) -> Result<PreparedCommand, RunFailure> {
    if use_upgrade {
        // The binary auto-detects its own install method, so no
        // package-manager knowledge is needed here. The subcommand comes
        // from the spec's own upgrade command (`opencode upgrade`,
        // `agy update`) — it differs per CLI and must not be assumed.
        let binary = existing.as_deref().expect("upgrade requires a binary");
        let args = upgrade_args(spec.upgrade_command.as_deref());
        let display = format!("{} {}", binary.display(), args.join(" "));
        let mut cmd = Command::new(binary);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        return Ok(PreparedCommand {
            command: cmd,
            display,
            timeout_message: format!("Update timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
            spawn_error_prefix: "Failed to run the upgrade",
            cleanup_path: None,
        });
    }

    match recipe {
        Some(InstallRecipe::Npm { package }) => {
            let effective_package = if is_update {
                format!("{package}@latest")
            } else {
                package.to_string()
            };
            Ok(prepare_npm_command(&effective_package)?)
        }
        Some(InstallRecipe::OfficialScript {
            url,
            dir_flag,
            windows_ps_url,
        }) => prepare_official_script_command(url, dir_flag, windows_ps_url, ctx).await,
        None => Err(RunFailure {
            command: spec.upgrade_command.clone(),
            message: "This provider has no unattended update path.".to_string(),
        }),
    }
}

fn prepare_npm_command(package: &str) -> Result<PreparedCommand, RunFailure> {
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

    let display = format!(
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

    Ok(PreparedCommand {
        command: cmd,
        display,
        timeout_message: format!("Install timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        spawn_error_prefix: "Failed to run npm",
        cleanup_path: None,
    })
}

/// Download one installer script body. Shared by the bash and PowerShell
/// official-script paths so both stage exactly the bytes that were fetched.
async fn fetch_installer_text(url: &str, display: &str) -> Result<String, RunFailure> {
    match crate::shared_client()
        .get(url)
        .timeout(Duration::from_secs(60))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.text().await {
            Ok(text) => Ok(text),
            Err(err) => Err(RunFailure {
                command: Some(display.to_string()),
                message: format!("Failed reading the installer script: {err}"),
            }),
        },
        Ok(resp) => Err(RunFailure {
            command: Some(display.to_string()),
            message: format!("Installer download failed with HTTP {}", resp.status()),
        }),
        Err(err) => Err(RunFailure {
            command: Some(display.to_string()),
            message: format!("Installer download failed: {err}"),
        }),
    }
}

/// Windows official-script path: download the vendor `.ps1` and run it with
/// `powershell -File` (argv-only, staged in a file we control). The bash
/// script cannot be used here — a `C:\...` path handed to Git Bash/WSL bash
/// loses its backslashes and the script is never found.
async fn prepare_powershell_script_command(
    url: &'static str,
    ctx: &StreamingContext,
) -> Result<PreparedCommand, RunFailure> {
    let Some(powershell) =
        resolve_cli_binary("powershell").or_else(|| resolve_cli_binary("pwsh"))
    else {
        return Err(RunFailure {
            command: None,
            message: "PowerShell was not found, so the vendor installer cannot run.".to_string(),
        });
    };
    let display = format!("powershell -File <{url}>");
    ctx.note("Downloading the vendor installer...");
    let script = fetch_installer_text(url, &display).await?;

    let script_path =
        std::env::temp_dir().join(format!("kumo-vendor-install-{}.ps1", std::process::id()));
    if let Err(err) = std::fs::write(&script_path, script) {
        return Err(RunFailure {
            command: Some(display),
            message: format!("Could not stage the installer script: {err}"),
        });
    }

    let mut cmd = Command::new(&powershell);
    cmd.arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    Ok(PreparedCommand {
        command: cmd,
        display,
        timeout_message: format!("Installer timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        spawn_error_prefix: "Failed to run the installer",
        cleanup_path: Some(script_path),
    })
}

async fn prepare_official_script_command(
    url: &'static str,
    dir_flag: &'static str,
    windows_ps_url: Option<&'static str>,
    ctx: &StreamingContext,
) -> Result<PreparedCommand, RunFailure> {
    if cfg!(windows) {
        if let Some(ps_url) = windows_ps_url {
            return prepare_powershell_script_command(ps_url, ctx).await;
        }
    }
    let Some(bash) = resolve_cli_binary("bash") else {
        return Err(RunFailure {
            command: None,
            message: "bash was not found, so the vendor installer cannot run.".to_string(),
        });
    };
    let target_dir = user_local_bin();
    let display = format!("bash <{url}> {dir_flag} {}", target_dir.display());

    // Fetch the vendor script ourselves rather than piping it through a shell, so
    // the exact bytes that will run are written to a file we control and the
    // command line stays argv-only (no shell parsing of remote text).
    ctx.note("Downloading the vendor installer...");
    let script = fetch_installer_text(url, &display).await?;

    if let Err(err) = std::fs::create_dir_all(&target_dir) {
        return Err(RunFailure {
            command: Some(display),
            message: format!("Could not create {}: {err}", target_dir.display()),
        });
    }

    let script_path =
        std::env::temp_dir().join(format!("kumo-vendor-install-{}.sh", std::process::id()));
    if let Err(err) = std::fs::write(&script_path, script) {
        return Err(RunFailure {
            command: Some(display),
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

    Ok(PreparedCommand {
        command: cmd,
        display,
        timeout_message: format!("Installer timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        spawn_error_prefix: "Failed to run the installer",
        cleanup_path: Some(script_path),
    })
}

enum StreamOutcome {
    Exited { exited_ok: bool },
    Cancelled,
    TimedOut(String),
    SpawnFailed(String),
}

/// Spawn a prepared installer, stream its piped stdout/stderr into the
/// shared tail, and resolve on exit, the install timeout, or cancellation
/// (both kill the child). The staged script file, if any, is removed
/// before returning on every path.
async fn spawn_and_stream(mut prepared: PreparedCommand, ctx: &StreamingContext) -> StreamOutcome {
    let outcome = spawn_and_stream_inner(&mut prepared, ctx).await;
    // The script is single-use staging, never a cache.
    if let Some(path) = &prepared.cleanup_path {
        let _ = std::fs::remove_file(path);
    }
    outcome
}

async fn spawn_and_stream_inner(
    prepared: &mut PreparedCommand,
    ctx: &StreamingContext,
) -> StreamOutcome {
    let mut child = match prepared.command.spawn() {
        Ok(child) => child,
        Err(err) => {
            return StreamOutcome::SpawnFailed(format!(
                "{}: {err}",
                prepared.spawn_error_prefix
            ));
        }
    };

    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(tokio::spawn(pump_stream(stdout, Arc::clone(&ctx.tail))));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(tokio::spawn(pump_stream(stderr, Arc::clone(&ctx.tail))));
    }

    enum Wait {
        Exited(std::io::Result<std::process::ExitStatus>),
        Cancelled,
    }
    let cancelled_poll = async {
        while !ctx.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let outcome = tokio::time::timeout(INSTALL_TIMEOUT, async {
        tokio::select! {
            res = child.wait() => Wait::Exited(res),
            _ = cancelled_poll => Wait::Cancelled,
        }
    })
    .await;

    let outcome = match outcome {
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            StreamOutcome::TimedOut(prepared.timeout_message.clone())
        }
        Ok(Wait::Cancelled) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            StreamOutcome::Cancelled
        }
        Ok(Wait::Exited(Ok(status))) => StreamOutcome::Exited {
            exited_ok: status.success(),
        },
        Ok(Wait::Exited(Err(err))) => StreamOutcome::SpawnFailed(format!(
            "{}: {err}",
            prepared.spawn_error_prefix
        )),
    };

    // Reader tasks end at pipe EOF once the child is gone; bound the join
    // so a grandchild holding the pipe cannot hang the run.
    for reader in readers {
        let _ = tokio::time::timeout(Duration::from_secs(2), reader).await;
    }

    outcome
}

/// Drain one installer pipe, cleaning each chunk the way a terminal would
/// replay it and appending the result to the shared bounded tail.
async fn pump_stream<R: AsyncRead + Unpin + Send + 'static>(
    mut reader: R,
    tail: Arc<std::sync::Mutex<String>>,
) {
    use tokio::io::AsyncReadExt;
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => {
                let text = String::from_utf8_lossy(&buf[..n]);
                let cleaned = clean_output(&text);
                append_to_tail(&tail, &cleaned);
            }
            Err(_) => break,
        }
    }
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
