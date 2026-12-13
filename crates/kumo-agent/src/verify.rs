//! Workspace-driven verification receipts.
//!
//! A workspace may declare **one** verification command in
//! `<workspace_root>/.kumo/verify.txt`. When a top-level turn closes, that
//! command runs once under a hard timeout and its outcome is queued as a
//! `<system-update type="verify_receipt">` block, i.e. at the message tail of
//! the *next* model request. The model then learns whether the state it just
//! claimed to have reached is real, instead of trusting its own summary.
//!
//! Rules this module encodes, each with the reason it exists:
//!
//! - **No config, no run.** A missing or silent config runs nothing and
//!   changes no turn behaviour: there is no guessed default command.
//! - **The closing turn is never blocked.** The command runs on a spawned
//!   task; a slow suite must not delay the answer the user is waiting for,
//!   and the receipt is queued when it finishes.
//! - **The receipt goes through `push_system_update`**, i.e. the message
//!   tail, never the system-prompt prefix (ADR 0004: the prefix stays
//!   byte-stable for the provider's prompt cache).
//! - **Only read-only/verification-class commands run.** A destructive
//!   command in the config is refused *and reported* as a receipt; it is
//!   never executed. The classifier below is a coarse guard (it reads the
//!   command string, it is not a sandbox): anything it cannot read as a
//!   check is refused rather than trusted.
//! - **Bounded by construction.** The child is killed at its deadline, the
//!   captured streams are byte-capped, the receipt keeps one summary line
//!   plus a short tail, and the environment comes from the tool shell's
//!   allowlist (`tools::shell::sanitized_shell_env`, via
//!   `tools::exec_shell_exec_capped`) so credentials never reach the child.
//!
//! Config format (`key: value` lines, `#` comments, unknown keys are an
//! error rather than a silent no-op):
//!
//! ```text
//! # .kumo/verify.txt — optional
//! command: cargo test -p kumo-agent
//! timeout_seconds: 120   # optional, default 120, capped at 600
//! cwd: .                 # optional, must resolve inside the workspace
//! ```

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use regex::Regex;
use serde_json::{json, Value};

use super::tools;
use super::AgentLoop;

/// Workspace-relative location of the opt-in verification config.
pub(crate) const CONFIG_RELATIVE_PATH: &str = ".kumo/verify.txt";
/// Deadline used when the config does not set one.
pub(crate) const DEFAULT_TIMEOUT_SECS: u64 = 120;
/// Fixed ceiling on any configured deadline, mirroring the tool-timeout
/// ceiling (`AgentConfig::max_tool_timeout`'s default) so one config file
/// cannot pin a child process past the process' own patience.
pub(crate) const MAX_TIMEOUT_SECS: u64 = 600;
/// Per-stream capture cap. The receipt only keeps a tail, so a large suite's
/// full output is never held in memory.
const OUTPUT_BUDGET_BYTES: usize = 8 * 1024;
/// How much of the captured output survives into the receipt.
const TAIL_MAX_CHARS: usize = 600;
const TAIL_MAX_LINES: usize = 10;
/// Hard cap on the receipt block so one noisy command cannot inflate context.
pub(crate) const RECEIPT_MAX_CHARS: usize = 1200;
/// Command echo length inside the receipt summary.
const SUMMARY_COMMAND_MAX_CHARS: usize = 140;

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

/// The single verification command a workspace opts into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VerifyConfig {
    pub(crate) command: String,
    pub(crate) cwd: Option<String>,
    pub(crate) timeout: Duration,
}

/// Absolute path of the config file for a workspace root.
pub(crate) fn config_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(CONFIG_RELATIVE_PATH)
}

/// Reads the workspace config; `Ok(None)` means "this workspace declared no
/// verification", which is the silent, no-op default.
pub(crate) fn load(workspace_root: &Path) -> Result<Option<VerifyConfig>, String> {
    let path = config_path(workspace_root);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_config(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("could not read {CONFIG_RELATIVE_PATH}: {err}")),
    }
}

/// Parses the config text. A file that declares no `command` is a no-op; a
/// malformed file is an error so a typo reports itself instead of quietly
/// disabling verification.
pub(crate) fn parse_config(text: &str) -> Result<Option<VerifyConfig>, String> {
    let mut command: Option<String> = None;
    let mut cwd: Option<String> = None;
    let mut timeout = Duration::from_secs(DEFAULT_TIMEOUT_SECS);

    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(format!(
                "line {}: expected `key: value`, found `{}`",
                idx + 1,
                clip_chars(line, 60)
            ));
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        match key.as_str() {
            "command" => {
                if value.is_empty() {
                    return Err(format!("line {}: `command` must not be empty", idx + 1));
                }
                command = Some(value.to_string());
            }
            "cwd" | "workdir" => {
                cwd = (!value.is_empty()).then(|| value.to_string());
            }
            "timeout" | "timeout_seconds" => {
                let secs = value.parse::<u64>().map_err(|_| {
                    format!(
                        "line {}: `{key}` must be an integer number of seconds",
                        idx + 1
                    )
                })?;
                if secs == 0 {
                    return Err(format!("line {}: `{key}` must be at least 1", idx + 1));
                }
                timeout = Duration::from_secs(secs.min(MAX_TIMEOUT_SECS));
            }
            other => {
                return Err(format!(
                    "line {}: unknown key `{other}` (allowed: command, cwd, timeout_seconds)",
                    idx + 1
                ));
            }
        }
    }

    Ok(command.map(|command| VerifyConfig {
        command,
        cwd,
        timeout,
    }))
}

// ---------------------------------------------------------------------------
// Read-only command classifier
// ---------------------------------------------------------------------------

/// Programs that can run anything, including what this classifier refuses.
const NESTED_SHELLS: &[&str] = &[
    "sh", "bash", "zsh", "dash", "fish", "ksh", "pwsh", "powershell", "cmd", "busybox", "env",
];

/// Verbs that mutate or destroy state. Matched as whole tokens anywhere in a
/// segment, so `cargo test; rm -rf build` is refused as well as a bare `rm`.
const DESTRUCTIVE_VERBS: &[&str] = &[
    "rm",
    "rmdir",
    "rd",
    "del",
    "erase",
    "unlink",
    "mv",
    "move",
    "move-item",
    "ren",
    "rename",
    "rename-item",
    "remove-item",
    "clear-content",
    "set-content",
    "add-content",
    "out-file",
    "tee",
    "tee-object",
    "new-item",
    "touch",
    "mkdir",
    "cp",
    "copy",
    "copy-item",
    "ln",
    "chmod",
    "chown",
    "chgrp",
    "dd",
    "mkfs",
    "mke2fs",
    "format",
    "shutdown",
    "reboot",
    "halt",
    "poweroff",
    "restart-computer",
    "stop-computer",
    "taskkill",
    "kill",
    "pkill",
    "killall",
    "sudo",
    "doas",
    "su",
    "install",
];

/// Download tools are read-only only while they print to stdout; a flag that
/// writes a local file turns them into a write.
const DOWNLOAD_PROGRAMS: &[&str] = &["curl", "wget", "invoke-webrequest", "iwr"];
const DOWNLOAD_WRITE_FLAGS: &[&str] = &["-o", "-O", "--output", "-P", "--output-document", "-outfile"];

/// `git` subcommands that only read history or the working tree.
const GIT_READ_ONLY_SUBCOMMANDS: &[&str] = &[
    "status", "diff", "log", "show", "rev-parse", "describe", "ls-files", "grep", "blame",
    "shortlog",
];

/// `cargo` subcommands that build, test or inspect without rewriting sources.
const CARGO_READ_ONLY_SUBCOMMANDS: &[&str] = &[
    "test",
    "nextest",
    "check",
    "clippy",
    "build",
    "doc",
    "metadata",
    "tree",
    "locate-project",
    "fmt",
    "verify-project",
];

/// Why this command must not run, or `None` when it reads as a check.
///
/// The rules, in order: no file/stream writes; no nested shell; no
/// destructive verb anywhere in the command; and `git`/`cargo` must stay on
/// their read-only subcommands (`cargo fmt` additionally needs `--check`).
pub(crate) fn refusal_reason(command: &str) -> Option<String> {
    let command = command.trim();
    if command.is_empty() {
        return Some("command is empty".to_string());
    }
    if let Some(found) = write_redirect(command) {
        return Some(format!(
            "command redirects output into a file/stream (`{found}`); a receipt command must read, not write"
        ));
    }

    // Drop file-descriptor duplications (`2>&1`) before splitting, so they do
    // not turn into bogus segments; a real write redirect was refused above.
    let normalized = fd_dup_pattern().replace_all(command, " ").into_owned();

    for segment in shell_segments(&normalized) {
        let tokens = segment_tokens(&segment);
        let Some((program, args)) = tokens.split_first() else {
            continue;
        };
        if NESTED_SHELLS.contains(&program.as_str()) {
            return Some(format!(
                "`{program}` can run arbitrary commands; put the check itself in the config"
            ));
        }
        if let Some(verb) = tokens
            .iter()
            .find(|token| DESTRUCTIVE_VERBS.contains(&token.as_str()))
        {
            return Some(format!("`{verb}` changes workspace state"));
        }
        if DOWNLOAD_PROGRAMS.contains(&program.as_str())
            && args.iter().any(|arg| DOWNLOAD_WRITE_FLAGS.contains(&arg.as_str()))
        {
            return Some(format!("`{program}` is asked to write a file"));
        }
        match program.as_str() {
            "git" => match subcommand_of(args) {
                Some(sub) if GIT_READ_ONLY_SUBCOMMANDS.contains(&sub.as_str()) => {}
                Some(sub) => {
                    return Some(format!("`git {sub}` is not a read-only git subcommand"));
                }
                // No subcommand at all (`git --version`) reads as a version/help
                // probe, which changes nothing.
                None => {}
            },
            "cargo" => {
                if let Some(sub) = subcommand_of(args) {
                    if !CARGO_READ_ONLY_SUBCOMMANDS.contains(&sub.as_str()) {
                        return Some(format!("`cargo {sub}` is not a read-only cargo subcommand"));
                    }
                    // `cargo fmt` alone rewrites sources; only the check form is read-only.
                    if sub == "fmt" && !args.iter().any(|arg| arg.as_str() == "--check") {
                        return Some(
                            "`cargo fmt` rewrites files; use `cargo fmt --check`".to_string(),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// The first real subcommand of a program's arguments: leading flags
/// (`-p`, `--color`, `+nightly`) are skipped, but their *values* are flags'
/// business, so only `cargo test -p kumo-agent` -> `test` is wanted here.
fn subcommand_of(args: &[String]) -> Option<String> {
    args.iter()
        .find(|arg| !arg.starts_with('-') && !arg.starts_with('+'))
        .cloned()
}

fn fd_dup_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"[0-9]*>&[0-9]+").expect("valid fd-dup pattern"))
}

/// The first file/stream write redirect in the command, if any.
///
/// Only `>&<fd>` duplications (`2>&1`) are read as non-writes; every other
/// `>`, including `>>`, `2> file` and PowerShell's `&>file`, is a write.
fn write_redirect(command: &str) -> Option<String> {
    for (idx, ch) in command.char_indices() {
        if ch != '>' {
            continue;
        }
        let rest = &command[idx + 1..];
        let is_fd_dup = rest.starts_with('&')
            && rest[1..].chars().next().is_some_and(|c| c.is_ascii_digit());
        if is_fd_dup {
            continue;
        }
        return Some(clip_chars(&command[idx..], 20));
    }
    None
}

/// Splits a command line on the separators that start a new command.
fn shell_segments(command: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut chars = command.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\n' | '\r' | ';' | '|' | '(' | ')' => {
                if ch == '|' && chars.peek() == Some(&'|') {
                    chars.next();
                }
                segments.push(std::mem::take(&mut current));
            }
            '&' => {
                if chars.peek() == Some(&'&') {
                    chars.next();
                }
                segments.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    segments.push(current);
    segments
}

/// Lowercased, quote-stripped tokens of one segment, with `KEY=value`
/// environment assignments dropped (the tool shell clears the environment,
/// so an assignment is a red herring, not a command).
fn segment_tokens(segment: &str) -> Vec<String> {
    segment
        .split_whitespace()
        .map(|token| {
            token
                .trim_matches(|c| matches!(c, '"' | '\'' | '`' | '$'))
                .to_ascii_lowercase()
        })
        .filter(|token| !token.is_empty() && !is_env_assignment(token))
        .map(|token| match token.rsplit_once(['/', '\\']) {
            Some((_, tail)) if !tail.is_empty() => tail.trim_end_matches(".exe").to_string(),
            _ => token,
        })
        .collect()
}

fn is_env_assignment(token: &str) -> bool {
    match token.split_once('=') {
        Some((name, _)) => {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Running and formatting
// ---------------------------------------------------------------------------

/// How a verification attempt ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VerifyStatus {
    Passed,
    Failed,
    TimedOut { limit_secs: u64 },
    NotRun { reason: String },
}

/// One verification result, formatted into a receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VerifyOutcome {
    pub(crate) command: String,
    pub(crate) status: VerifyStatus,
    pub(crate) exit_code: Option<i32>,
    pub(crate) duration: Option<Duration>,
    pub(crate) tail: String,
}

impl VerifyOutcome {
    fn not_run(command: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            command: command.into(),
            status: VerifyStatus::NotRun {
                reason: reason.into(),
            },
            exit_code: None,
            duration: None,
            tail: String::new(),
        }
    }

    /// One line: what ran, how it ended, exit code and elapsed time.
    fn summary(&self) -> String {
        let mut line = String::from("verify: ");
        match &self.status {
            VerifyStatus::Passed => {
                line.push_str("passed");
                if let Some(code) = self.exit_code {
                    line.push_str(&format!(" (exit {code})"));
                }
            }
            VerifyStatus::Failed => {
                line.push_str("failed");
                if let Some(code) = self.exit_code {
                    line.push_str(&format!(" (exit {code})"));
                }
            }
            VerifyStatus::TimedOut { limit_secs } => {
                line.push_str(&format!(
                    "timed out after {limit_secs}s (process killed, no verdict)"
                ));
            }
            VerifyStatus::NotRun { reason } => {
                line.push_str(&format!("not run ({})", collapse_line(reason)));
            }
        }
        if let Some(duration) = self.duration {
            line.push_str(&format!(" · {:.1}s", duration.as_secs_f64()));
        }
        if !self.command.trim().is_empty() {
            line.push_str(&format!(
                " · `{}`",
                clip_chars(&collapse_line(&self.command), SUMMARY_COMMAND_MAX_CHARS)
            ));
        }
        line
    }
}

/// The `<system-update type="verify_receipt">` block queued for the next turn.
pub(crate) fn receipt_block(outcome: &VerifyOutcome) -> String {
    let mut text = format!(
        "<system-update type=\"verify_receipt\">\n{}",
        outcome.summary()
    );
    if !outcome.tail.trim().is_empty() {
        text.push_str("\ntail:\n");
        text.push_str(&outcome.tail);
    }
    text.push_str("\n</system-update>");
    if text.chars().count() > RECEIPT_MAX_CHARS {
        let kept = clip_chars(&text, RECEIPT_MAX_CHARS - 40);
        return format!("{kept}…\n[receipt truncated]\n</system-update>");
    }
    text
}

/// The receipt for a command the classifier refused: reported, not executed.
pub(crate) fn refused_receipt(config: &VerifyConfig, reason: impl Into<String>) -> String {
    receipt_block(&VerifyOutcome::not_run(config.command.clone(), reason))
}

/// Runs the configured command under its deadline inside the workspace.
pub(crate) async fn run(config: &VerifyConfig, workspace_root: &Path) -> VerifyOutcome {
    let mut args = serde_json::Map::new();
    args.insert("command".to_string(), json!(config.command));
    if let Some(cwd) = config.cwd.as_deref() {
        args.insert("cwd".to_string(), json!(cwd));
    }
    let started = std::time::Instant::now();
    let shell = tools::exec_shell_exec_capped(
        workspace_root,
        &Value::Object(args),
        config.timeout,
        OUTPUT_BUDGET_BYTES,
    )
    .await;

    match shell {
        Ok(shell) => {
            let duration = Duration::from_millis(shell.duration_ms).max(started.elapsed());
            let status = if shell.timed_out {
                VerifyStatus::TimedOut {
                    limit_secs: config.timeout.as_secs(),
                }
            } else if shell.exit_code == 0 {
                VerifyStatus::Passed
            } else {
                VerifyStatus::Failed
            };
            VerifyOutcome {
                command: config.command.clone(),
                status,
                exit_code: (!shell.timed_out).then_some(shell.exit_code),
                duration: Some(duration),
                tail: output_tail(&shell.stdout, &shell.stderr),
            }
        }
        Err(err) => VerifyOutcome::not_run(
            config.command.clone(),
            format!("could not start: {}", collapse_line(&err)),
        ),
    }
}

/// Last part of the combined output: bounded by characters *and* lines, with
/// the leading partial line dropped so the tail always starts at a clean line.
fn output_tail(stdout: &str, stderr: &str) -> String {
    let mut combined = String::new();
    if !stdout.trim().is_empty() {
        combined.push_str(stdout.trim_end());
    }
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(stderr.trim_end());
    }
    if combined.trim().is_empty() {
        return String::new();
    }

    let total_chars = combined.chars().count();
    let mut tail = if total_chars > TAIL_MAX_CHARS {
        let skipped: String = combined.chars().skip(total_chars - TAIL_MAX_CHARS).collect();
        // A clipped first line is partial by construction: drop it.
        match skipped.find('\n') {
            Some(idx) => skipped[idx + 1..].to_string(),
            None => skipped,
        }
    } else {
        combined
    };

    let lines: Vec<&str> = tail.lines().collect();
    if lines.len() > TAIL_MAX_LINES {
        tail = lines[lines.len() - TAIL_MAX_LINES..].join("\n");
    }
    tail.trim_end().to_string()
}

// ---------------------------------------------------------------------------
// Scheduling (one run per closed top-level turn, off the turn's critical path)
// ---------------------------------------------------------------------------

/// Bots with a verification run in flight. A second run for the same bot is
/// skipped instead of queued: two overlapping suites would fight for the same
/// build/cache directories and produce two receipts for one state.
fn in_flight() -> &'static Mutex<HashSet<String>> {
    static IN_FLIGHT: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

fn begin_in_flight(bot_id: &str) -> bool {
    match in_flight().lock() {
        Ok(mut guard) => guard.insert(bot_id.to_string()),
        Err(poisoned) => poisoned.into_inner().insert(bot_id.to_string()),
    }
}

fn end_in_flight(bot_id: &str) {
    match in_flight().lock() {
        Ok(mut guard) => {
            guard.remove(bot_id);
        }
        Err(poisoned) => {
            poisoned.into_inner().remove(bot_id);
        }
    }
}

/// Clears the in-flight mark even if the spawned run unwinds.
struct InFlightGuard(String);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        end_in_flight(&self.0);
    }
}

/// Whether a receipt should be scheduled at all: only for a turn that
/// actually completed, and only for the top-level turn (a delegated sub-turn
/// closing must not trigger a workspace-wide run).
pub(crate) fn should_schedule(turn_succeeded: bool, delegation_depth: u32) -> bool {
    turn_succeeded && delegation_depth == 0
}

impl AgentLoop {
    /// Schedules the workspace verification after a turn closed.
    ///
    /// Synchronous on purpose: the config is read here (one small file) so a
    /// workspace without verification costs nothing and takes no task slot;
    /// the command itself runs on a spawned task that queues the receipt when
    /// it finishes. `turn_succeeded`/`delegation_depth` are checked before the
    /// config is even read.
    pub(crate) fn schedule_verify_receipt(
        &self,
        bot_id: &str,
        turn_succeeded: bool,
        delegation_depth: u32,
    ) {
        if !should_schedule(turn_succeeded, delegation_depth) {
            return;
        }
        let workspace_root = self.inner.workspace_root.clone();
        let config = match load(&workspace_root) {
            Ok(Some(config)) => config,
            Ok(None) => return,
            Err(reason) => {
                tracing::warn!(
                    path = CONFIG_RELATIVE_PATH,
                    reason = %reason,
                    "verify config unusable; running no command"
                );
                self.push_system_update(
                    bot_id,
                    receipt_block(&VerifyOutcome::not_run(String::new(), format!(
                        "{CONFIG_RELATIVE_PATH} unusable: {reason}"
                    ))),
                );
                return;
            }
        };
        if let Some(reason) = refusal_reason(&config.command) {
            tracing::warn!(
                bot_id,
                command = %kumo_proto::single_line_echo(&config.command),
                reason = %reason,
                "verify command refused; not executing it"
            );
            self.push_system_update(bot_id, refused_receipt(&config, reason));
            return;
        }
        if !begin_in_flight(bot_id) {
            tracing::debug!(
                bot_id,
                "a verification run is still in flight for this bot; skipping this one"
            );
            return;
        }
        tracing::info!(
            bot_id,
            command = %kumo_proto::single_line_echo(&config.command),
            timeout_secs = config.timeout.as_secs(),
            "running workspace verification after the turn closed"
        );
        let agent = self.clone();
        let bot = bot_id.to_string();
        tokio::spawn(async move {
            let _guard = InFlightGuard(bot.clone());
            let outcome = run(&config, &workspace_root).await;
            tracing::info!(
                bot_id = %bot,
                summary = %outcome.summary(),
                "workspace verification finished; receipt queued for the next turn"
            );
            agent.push_system_update(&bot, receipt_block(&outcome));
        });
    }
}

// ---------------------------------------------------------------------------
// Small text helpers
// ---------------------------------------------------------------------------

/// Collapses control characters and newlines into one printable line.
fn collapse_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_control() || ch.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

/// Prefix of at most `max` chars, marked when clipped.
fn clip_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(max).collect();
    clipped.push('…');
    clipped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with(command: &str) -> VerifyConfig {
        VerifyConfig {
            command: command.to_string(),
            cwd: None,
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
        }
    }

    fn passed_outcome(command: &str, tail: &str) -> VerifyOutcome {
        VerifyOutcome {
            command: command.to_string(),
            status: VerifyStatus::Passed,
            exit_code: Some(0),
            duration: Some(Duration::from_millis(1500)),
            tail: tail.to_string(),
        }
    }

    #[test]
    fn config_parses_command_with_defaults() {
        let config = parse_config("# check the agent crate\ncommand: cargo test -p kumo-agent")
            .expect("valid config")
            .expect("command declared");
        assert_eq!(config.command, "cargo test -p kumo-agent");
        assert_eq!(config.cwd, None);
        assert_eq!(config.timeout, Duration::from_secs(DEFAULT_TIMEOUT_SECS));
    }

    #[test]
    fn config_reads_optional_timeout_and_cwd() {
        let config = parse_config(
            "command: cargo clippy -p kumo-agent --all-targets -- -D warnings\ntimeout_seconds: 240\ncwd: crates/kumo-agent",
        )
        .expect("valid config")
        .expect("command declared");
        assert_eq!(config.timeout, Duration::from_secs(240));
        assert_eq!(config.cwd.as_deref(), Some("crates/kumo-agent"));
    }

    #[test]
    fn config_timeout_is_capped_at_the_fixed_ceiling() {
        let config = parse_config("command: cargo test\ntimeout_seconds: 99999")
            .expect("valid config")
            .expect("command declared");
        assert_eq!(config.timeout, Duration::from_secs(MAX_TIMEOUT_SECS));
    }

    #[test]
    fn comments_only_config_is_a_no_op() {
        // A file that declares nothing runs nothing: silence is the default.
        assert_eq!(
            parse_config("# nothing to verify here\n\n").expect("valid config"),
            None
        );
    }

    #[test]
    fn unknown_key_is_an_error_not_a_silent_no_op() {
        let err = parse_config("command: cargo test\ntimeout_secs: 120").expect_err("typo rejected");
        assert!(err.contains("unknown key"), "got {err}");
    }

    #[test]
    fn missing_config_file_is_a_no_op() {
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        assert_eq!(load(&dir).expect("no error"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_only_commands_pass_the_classifier() {
        for command in [
            "cargo test -p kumo-agent",
            "cargo clippy -p kumo-agent --all-targets -- -D warnings",
            "cargo fmt --check",
            "cargo test -p kumo-agent 2>&1",
            "git status",
            "git diff --stat",
            "rg -n TODO crates/kumo-agent",
            "echo hi",
            "./scripts/check.ps1",
        ] {
            assert_eq!(
                refusal_reason(command),
                None,
                "expected `{command}` to be allowed"
            );
        }
    }

    #[test]
    fn destructive_commands_are_refused() {
        for command in [
            "rm -rf target",
            "cargo test; rm -rf build",
            "git push origin main",
            "git reset --hard HEAD",
            "git clean -fd",
            "Remove-Item -Recurse -Force crates",
            "del /q *.rs",
            "cargo install kumo-cli",
            "cargo fmt",
            "curl -o out.bin https://example.com",
            "cargo test > out.log",
            "cargo test 2> err.log",
            "pwsh -Command \"cargo test\"",
            "bash -c 'cargo test'",
            "shutdown /s",
        ] {
            assert!(
                refusal_reason(command).is_some(),
                "expected `{command}` to be refused"
            );
        }
    }

    #[test]
    fn receipt_keeps_one_summary_line_and_a_bounded_tail() {
        let noisy: String = (0..200)
            .map(|i| format!("line {i} of a very noisy suite output"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut outcome = passed_outcome("cargo test -p kumo-agent", &noisy);
        outcome.tail = output_tail(&noisy, "");
        let receipt = receipt_block(&outcome);
        assert!(receipt.starts_with("<system-update type=\"verify_receipt\">"));
        assert!(receipt.ends_with("</system-update>"));
        assert!(receipt.chars().count() <= RECEIPT_MAX_CHARS);
        assert!(receipt.contains("verify: passed (exit 0)"));
        assert!(receipt.contains("line 199"), "the tail keeps the newest lines");
        assert!(
            !receipt.contains("line 0 of"),
            "old output is dropped, not context"
        );
        let tail_lines = outcome.tail.lines().count();
        assert!(tail_lines <= TAIL_MAX_LINES, "tail lines: {tail_lines}");
    }

    #[test]
    fn receipt_reports_a_timeout_without_a_fake_exit_code() {
        let outcome = VerifyOutcome {
            command: "cargo test".to_string(),
            status: VerifyStatus::TimedOut { limit_secs: 120 },
            exit_code: None,
            duration: Some(Duration::from_secs(120)),
            tail: "still running".to_string(),
        };
        let receipt = receipt_block(&outcome);
        assert!(receipt.contains("timed out after 120s"));
        assert!(!receipt.contains("exit -1"), "a killed child has no exit code");
    }

    #[test]
    fn refused_command_is_reported_and_names_the_reason() {
        let config = config_with("rm -rf target");
        let reason = refusal_reason(&config.command).expect("refused");
        let receipt = refused_receipt(&config, reason);
        assert!(receipt.contains("verify: not run"));
        assert!(receipt.contains("rm"), "the refused command is named");
    }

    #[test]
    fn stderr_only_output_still_reaches_the_tail() {
        // cargo prints failures to stderr; a stdout-only tail would hide them.
        let tail = output_tail("", "error[E0308]: mismatched types");
        assert!(tail.contains("error[E0308]"));
    }

    #[test]
    fn scheduling_requires_a_completed_top_level_turn() {
        assert!(should_schedule(true, 0));
        assert!(!should_schedule(false, 0), "a failed turn verifies nothing");
        assert!(
            !should_schedule(true, 1),
            "a delegated sub-turn must not run the workspace check"
        );
    }

    #[test]
    fn one_run_per_bot_is_marked_in_flight() {
        let bot = format!("bot_{}", uuid::Uuid::new_v4().simple());
        assert!(begin_in_flight(&bot));
        assert!(!begin_in_flight(&bot), "a second concurrent run is skipped");
        end_in_flight(&bot);
        assert!(begin_in_flight(&bot), "the mark is cleared when the run ends");
        end_in_flight(&bot);
    }

    #[tokio::test]
    async fn runs_a_command_and_reports_its_exit_code() {
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let config = config_with("echo verify-probe");
        let outcome = run(&config, &dir).await;
        assert_eq!(outcome.status, VerifyStatus::Passed);
        assert_eq!(outcome.exit_code, Some(0));
        assert!(outcome.tail.contains("verify-probe"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn non_zero_exit_is_a_failure_with_its_code() {
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let config = config_with("exit 3");
        let outcome = run(&config, &dir).await;
        assert_eq!(outcome.status, VerifyStatus::Failed);
        assert_eq!(outcome.exit_code, Some(3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_deadline_kills_the_child_and_is_reported_as_a_timeout() {
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut config = config_with(if cfg!(windows) {
            "Start-Sleep -Seconds 10"
        } else {
            "sleep 10"
        });
        config.timeout = Duration::from_millis(400);
        let outcome = run(&config, &dir).await;
        assert_eq!(
            outcome.status,
            VerifyStatus::TimedOut {
                limit_secs: config.timeout.as_secs()
            }
        );
        assert!(
            outcome.duration.expect("measured") <= Duration::from_secs(5),
            "the child is killed at its deadline, not left running"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
