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
//! - **Only allowlisted verification commands run.** The config is *not* a
//!   trust boundary (see [`CONFIG_IS_TRUSTED_INPUT`]): the bot's own
//!   filesystem tools can write this file, so a config line is
//!   model-influenceable input. The closed allowlist below — not the file's
//!   origin — is what keeps it from becoming an approval-free shell: an
//!   unknown program or argument is refused *and reported* as a receipt
//!   (`verify: not run (…)`) and never executed.
//! - **Bounded by construction.** The child is killed at its deadline, the
//!   captured streams are byte-capped, the receipt keeps one summary line
//!   plus a short tail, and the environment comes from the tool shell's
//!   allowlist (`tools::shell::sanitized_shell_env`, via
//!   `tools::exec_shell_exec_capped`) so credentials never reach the child.
//! - **Deadline scope (known limit).** The deadline kills the direct child;
//!   that kill lives in `tools::exec_shell_exec_capped`, which on Windows
//!   terminates only `powershell.exe`, so a grandchild it already spawned
//!   (e.g. `cargo`) can outlive the kill exactly as it can for `shell_exec`.
//!   The receipt still closes at the deadline: the captured pipes are
//!   abandoned after a short grace period, so a slow suite can never hold the
//!   receipt open indefinitely.
//! - **Exit-code fidelity.** The verdict is exact on every platform: only a
//!   zero exit passes. The *number* is not always the command's own — the
//!   Windows tool shell runs the line through `powershell -Command`, which
//!   reports `1` for any failing native command (measured: `git status`
//!   outside a repository is 128 directly and through `cmd /c`, 1 through the
//!   wrapper). The receipt therefore says "exact code hidden by the shell
//!   wrapper" instead of printing that 1 as the command's status
//!   ([`ExitCodeSource`]); on unix `sh -c` forwards the single command's code.
//!
//! Config format (`key: value` lines, whole-line `#` comments only, unknown
//! keys are an error rather than a silent no-op):
//!
//! ```text
//! # .kumo/verify.txt — optional
//! # timeout_seconds defaults to 120 and is capped at 600
//! command: cargo test -p kumo-agent
//! timeout_seconds: 120
//! cwd: .
//! ```
//!
//! Inline `# …` at the end of a value line is **not** stripped: it becomes
//! part of the value, so put comments on their own lines.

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
/// Whether the config file may be treated as an operator-only channel.
///
/// It may not: `.kumo/verify.txt` sits inside the workspace, and the bot's
/// own `fs_write`/`fs_edit` tools can write it. A plain file carries no
/// writer identity to check, so this constant records the decision instead of
/// pretending otherwise: the config is **untrusted input**, and the allowlist
/// in [`refusal_reason`] is the only thing standing between a written line
/// and an approval-free process. Keep it closed.
pub(crate) const CONFIG_IS_TRUSTED_INPUT: bool = false;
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

/// Programs a receipt command may start with. Closed list: the config is
/// untrusted input, so anything that is not recognisably a check is refused.
const ALLOWED_PROGRAMS: &[&str] = &[
    "cargo", "git", "python", "python3", "py", "pwsh", "powershell",
];

/// Shell wrappers: allowed only as a pass-through that runs one already
/// allowed command (Windows check scripts are invoked this way). Never
/// nested, never `-EncodedCommand`, never `-File`.
const SHELL_WRAPPERS: &[&str] = &["pwsh", "powershell"];

/// Flags refused anywhere outside a wrapper: they write a file, run inline
/// code, read an encoded script, or hand execution to another interpreter.
const REFUSED_FLAGS: &[&str] = &[
    "-o",
    "--output",
    "--output-document",
    "--outfile",
    "-outfile",
    "-c",
    "-e",
    "-i",
    "-xf",
    "-xvf",
    "-xzf",
    "-czf",
    "-cjf",
    "-encodedcommand",
    "-encodedcommands",
    "-file",
    "-noexit",
    "-redirectstandardoutput",
    "-redirectstandarderror",
    "--ext-diff",
    "--textconv",
];

/// Prefixes of the same refusal class, so `--output=file.txt` is caught too.
const REFUSED_FLAG_PREFIXES: &[&str] = &["--output=", "-outfile=", "--output-document="];

/// `cargo` subcommands that build, test or inspect without rewriting sources.
const CARGO_ALLOWED_SUBCOMMANDS: &[&str] = &[
    "test", "nextest", "check", "clippy", "build", "fmt", "doc", "metadata", "tree",
];

/// `git` subcommands a receipt may run, with their read-only flag sets.
const GIT_STATUS_FLAGS: &[&str] = &[
    "--porcelain",
    "--short",
    "--branch",
    "--ignored",
    "--untracked-files",
    "--no-ahead-behind",
    "--show-stash",
    "--long",
    "-b",
    "-s",
    "-u",
];
const GIT_DIFF_FLAGS: &[&str] = &[
    "--stat",
    "--numstat",
    "--shortstat",
    "--compact-summary",
    "--name-only",
    "--name-status",
    "--no-color",
    "--patch",
    "--no-patch",
    "--cached",
    "--staged",
    "--exit-code",
    "--quiet",
    "-p",
    "-s",
    "--",
];

/// Flags a test runner may take after `python -m unittest|pytest`. Everything
/// else (notably `-c`, `-e`, `-i`) is refused, so the value line can never
/// smuggle inline code in behind a legitimate module name.
const PYTHON_TEST_FLAGS: &[&str] = &[
    "-s",
    "-p",
    "-t",
    "-v",
    "-q",
    "-x",
    "-k",
    "-n",
    "-r",
    "--pattern",
    "--start-directory",
    "--top-level-directory",
    "--verbose",
    "--quiet",
    "--failfast",
    "--buffer",
    "--locals",
    "--durations",
    "--maxfail",
    "--tb",
    "--strict-markers",
    "--strict",
    "--exitfirst",
    "--no-header",
    "--collect-only",
    "--disable-warnings",
    "--workers",
    "--dist",
    "--reruns",
];

/// Why this command must not run, or `None` when it is an allowlisted check.
///
/// The order is deliberate: no file/stream write, exactly one command (no
/// chaining or pipelines), then a closed program allowlist with per-program
/// argument rules. A shell wrapper is unwrapped and its inner command is
/// classified by the same rules at depth 1.
pub(crate) fn refusal_reason(command: &str) -> Option<String> {
    classify(command, 0)
}

fn classify(command: &str, depth: usize) -> Option<String> {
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
    let segments: Vec<String> = shell_segments(&normalized)
        .into_iter()
        .filter(|segment| !segment.trim().is_empty())
        .collect();
    if segments.len() != 1 {
        return Some(format!(
            "only one command may run; chaining and pipelines are refused ({} commands found)",
            segments.len()
        ));
    }
    let segment = segments.into_iter().next().unwrap_or_default();

    let raw = raw_tokens(&segment);
    let Some(first) = raw.first() else {
        return Some("command is empty".to_string());
    };
    if is_env_assignment(first) {
        return Some("environment assignments are not allowed in a receipt command".to_string());
    }
    let program = program_name(first);
    if SHELL_WRAPPERS.contains(&program.as_str()) {
        if depth > 0 {
            return Some(format!("nested `{program}` wrapper is not allowed"));
        }
        return classify_wrapper(&program, &raw[1..], depth);
    }
    if !ALLOWED_PROGRAMS.contains(&program.as_str()) {
        return Some(format!(
            "unsupported command `{program}`; allowed programs: {}",
            ALLOWED_PROGRAMS.join(", ")
        ));
    }
    let args: Vec<String> = raw[1..]
        .iter()
        .map(|token| normalized_arg(token.as_str()))
        .collect();
    if let Some(flag) = refused_flag(&args) {
        return Some(format!(
            "argument `{flag}` writes a file, runs inline code or reads an encoded script"
        ));
    }
    match program.as_str() {
        "cargo" => check_cargo(&args),
        "git" => check_git(&args),
        "python" | "python3" | "py" => check_python(&args),
        other => Some(format!("unsupported command `{other}`")),
    }
}

/// One pass-through wrapper: `-NoProfile`/`-NonInteractive` flags, then
/// `-Command <inner>`, where `inner` must be a single allowlisted command.
fn classify_wrapper(program: &str, raw_args: &[String], depth: usize) -> Option<String> {
    let mut idx = 0;
    let mut inner: Option<String> = None;
    while idx < raw_args.len() {
        let flag = raw_args[idx].to_ascii_lowercase();
        match flag.as_str() {
            "-noprofile" | "-noninteractive" => idx += 1,
            "-command" | "-c" => {
                inner = Some(raw_args[idx + 1..].join(" "));
                break;
            }
            _ => {
                return Some(format!(
                    "`{program} {flag}` is not allowed; only -NoProfile/-NonInteractive plus -Command <allowed command>"
                ));
            }
        }
    }
    let Some(inner) = inner else {
        return Some(format!(
            "`{program}` must pass the check with -Command <allowed command>"
        ));
    };
    let inner = inner
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\''))
        .trim()
        .to_string();
    if inner.is_empty() {
        return Some(format!("`{program} -Command` carried no command"));
    }
    classify(&inner, depth + 1)
}

fn check_cargo(args: &[String]) -> Option<String> {
    let Some(sub) = subcommand_of(args) else {
        return Some("`cargo` needs an explicit verification subcommand".to_string());
    };
    if !CARGO_ALLOWED_SUBCOMMANDS.contains(&sub.as_str()) {
        return Some(format!(
            "`cargo {sub}` is not an allowed verification subcommand; allowed: {}",
            CARGO_ALLOWED_SUBCOMMANDS.join(", ")
        ));
    }
    // `cargo fmt` alone rewrites sources; only the check form is read-only.
    if sub == "fmt" && !args.iter().any(|arg| arg == "--check") {
        return Some("`cargo fmt` rewrites files; use `cargo fmt --check`".to_string());
    }
    None
}

fn check_git(args: &[String]) -> Option<String> {
    let Some(sub) = args
        .iter()
        .find(|arg| !arg.starts_with('-') && !arg.starts_with('+'))
    else {
        return Some("`git` needs `status` or `diff`".to_string());
    };
    let allowed = match sub.as_str() {
        "status" => GIT_STATUS_FLAGS,
        "diff" => GIT_DIFF_FLAGS,
        other => {
            return Some(format!(
                "`git {other}` is not a read-only git subcommand; allowed: status, diff"
            ));
        }
    };
    check_flags(args, allowed, "git")
}

fn check_python(args: &[String]) -> Option<String> {
    if args.first().map(String::as_str) != Some("-m") {
        return Some(
            "python may only run a test module: `python -m unittest` or `python -m pytest`"
                .to_string(),
        );
    }
    let Some(module) = args.get(1) else {
        return Some("python -m needs a module: unittest or pytest".to_string());
    };
    if module != "unittest" && module != "pytest" {
        return Some(format!(
            "`python -m {module}` is not a test runner; allowed: unittest, pytest"
        ));
    }
    for token in &args[2..] {
        if token.starts_with('-') && !PYTHON_TEST_FLAGS.contains(&token.as_str()) {
            return Some(format!("unsupported test-runner argument `{token}`"));
        }
    }
    None
}

/// Rejects any flag outside `allowed` (path/ref values without a leading `-`
/// are selector arguments and stay allowed).
fn check_flags(args: &[String], allowed: &[&str], label: &str) -> Option<String> {
    args.iter()
        .find(|arg| arg.starts_with('-') && !allowed.contains(&arg.as_str()))
        .map(|flag| format!("unsupported `{label}` argument `{flag}`"))
}

fn refused_flag(args: &[String]) -> Option<String> {
    args.iter()
        .find(|token| {
            REFUSED_FLAGS.contains(&token.as_str())
                || REFUSED_FLAG_PREFIXES
                    .iter()
                    .any(|prefix| token.starts_with(prefix))
        })
        .cloned()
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

fn raw_tokens(segment: &str) -> Vec<String> {
    segment.split_whitespace().map(str::to_string).collect()
}

/// Lowercased, quote-stripped form of one argument (paths are **kept**: they
/// are selector values, not program names).
fn normalized_arg(token: &str) -> String {
    token
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .to_ascii_lowercase()
}

/// The program a token names: quotes, directories and a `.exe` suffix are
/// stripped before the allowlist sees it (`.\scripts\cargo.exe` -> `cargo`).
fn program_name(token: &str) -> String {
    let token = token.trim_matches(|c| matches!(c, '"' | '\'' | '`'));
    let tail = match token.rsplit_once(['/', '\\']) {
        Some((_, tail)) if !tail.is_empty() => tail,
        _ => token,
    };
    tail.trim_end_matches(".exe").to_ascii_lowercase()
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

/// Whether the reported exit code is the command's own.
///
/// The runner this module has is `tools::exec_shell_exec_capped`, and on
/// Windows it starts `powershell.exe -Command <line>`. PowerShell does not
/// propagate a native command's exit code: measured, `git status` outside a
/// repository exits 128 directly and through `cmd /c`, but the wrapper reports
/// **1**. The verdict (zero vs non-zero) therefore stays exact, while the exact
/// number is only trustworthy when nothing interposes a wrapper — on unix
/// `sh -c` forwards the single command's status unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExitCodeSource {
    /// The reported code is the command's own.
    Process,
    /// A wrapper reported the code; only zero vs non-zero is trustworthy.
    ShellWrapper,
}

/// Which source applies for a given command line (see [`ExitCodeSource`]).
///
/// Two ways the number can be lost: the platform's tool shell is Windows
/// PowerShell, or the configured line is itself a `pwsh`/`powershell` wrapper
/// (allowed, but it reports its own code rather than the inner one).
pub(crate) fn exit_code_source_for(command: &str) -> ExitCodeSource {
    if cfg!(windows) || command_is_shell_wrapper(command) {
        ExitCodeSource::ShellWrapper
    } else {
        ExitCodeSource::Process
    }
}

/// True when the line's program is one of the allowed shell wrappers.
fn command_is_shell_wrapper(command: &str) -> bool {
    let normalized = fd_dup_pattern()
        .replace_all(command.trim(), " ")
        .into_owned();
    let Some(first) = shell_segments(&normalized)
        .into_iter()
        .find(|segment| !segment.trim().is_empty())
    else {
        return false;
    };
    let tokens = raw_tokens(&first);
    let Some(program) = tokens.first() else {
        return false;
    };
    SHELL_WRAPPERS.contains(&program_name(program).as_str())
}

/// One verification result, formatted into a receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VerifyOutcome {
    pub(crate) command: String,
    pub(crate) status: VerifyStatus,
    pub(crate) exit_code: Option<i32>,
    pub(crate) exit_code_source: ExitCodeSource,
    pub(crate) duration: Option<Duration>,
    pub(crate) tail: String,
}

impl VerifyOutcome {
    fn not_run(command: impl Into<String>, reason: impl Into<String>) -> Self {
        let command = command.into();
        let exit_code_source = exit_code_source_for(&command);
        Self {
            status: VerifyStatus::NotRun {
                reason: reason.into(),
            },
            command,
            exit_code: None,
            exit_code_source,
            duration: None,
            tail: String::new(),
        }
    }

    /// One line: what ran, how it ended, exit code and elapsed time.
    ///
    /// A non-zero result is always a failure; when the wrapper hid the exact
    /// number the line says so instead of printing a number that only means
    /// "something failed".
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
                match (self.exit_code, self.exit_code_source) {
                    (Some(code), ExitCodeSource::Process) => {
                        line.push_str(&format!(" (exit {code})"));
                    }
                    (Some(_), ExitCodeSource::ShellWrapper) => {
                        line.push_str(" (non-zero exit; exact code hidden by the shell wrapper)");
                    }
                    (None, _) => {}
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
///
/// The command is classified **again** here rather than trusted from the
/// caller: a config line is model-influenceable input, so the runner is the
/// last place that can refuse it and it must not depend on every future
/// caller remembering to classify first.
pub(crate) async fn run(config: &VerifyConfig, workspace_root: &Path) -> VerifyOutcome {
    if let Some(reason) = refusal_reason(&config.command) {
        return VerifyOutcome::not_run(config.command.clone(), reason);
    }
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
            // The contract stays exact: only a zero exit is a pass, anything
            // non-zero is a failure, whether or not the wrapper preserved the
            // number (see `ExitCodeSource`).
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
                exit_code_source: exit_code_source_for(&config.command),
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

/// Workspaces with a verification run in flight.
///
/// Keyed by the **workspace path**, not the bot: two bots in one workspace
/// would otherwise start two suites that fight for the same `target/` lock
/// and produce two receipts for one state. The mark makes the second run skip
/// visibly (a receipt says so) instead of queuing silently.
fn in_flight() -> &'static Mutex<HashSet<PathBuf>> {
    static IN_FLIGHT: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

fn begin_in_flight(workspace_root: &Path) -> bool {
    let key = workspace_root.to_path_buf();
    match in_flight().lock() {
        Ok(mut guard) => guard.insert(key),
        Err(poisoned) => poisoned.into_inner().insert(key),
    }
}

fn end_in_flight(workspace_root: &Path) {
    let key = workspace_root.to_path_buf();
    match in_flight().lock() {
        Ok(mut guard) => {
            guard.remove(&key);
        }
        Err(poisoned) => {
            poisoned.into_inner().remove(&key);
        }
    }
}

/// Clears the in-flight mark even if the spawned run unwinds.
struct InFlightGuard(PathBuf);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        end_in_flight(&self.0);
    }
}

/// Whether a receipt should be scheduled at all.
///
/// `turn_left_state` is true when the turn either completed or was closed by
/// a loop breaker: both leave persisted tool results and a claimed state, so
/// both are worth verifying. A cancelled, timed-out or hook-blocked turn is
/// not (nothing was claimed), and a delegated sub-turn never triggers a
/// workspace-wide run.
pub(crate) fn should_schedule(turn_left_state: bool, delegation_depth: u32) -> bool {
    turn_left_state && delegation_depth == 0
}

impl AgentLoop {
    /// Schedules the workspace verification after a turn closed.
    ///
    /// Synchronous on purpose: the config is read here (one small file) so a
    /// workspace without verification costs nothing and takes no task slot;
    /// the command itself runs on a spawned task that queues the receipt when
    /// it finishes. `delegation_depth` and the turn's outcome are checked
    /// before the config is even read.
    pub(crate) fn schedule_verify_receipt(
        &self,
        bot_id: &str,
        turn_left_state: bool,
        delegation_depth: u32,
    ) {
        if !should_schedule(turn_left_state, delegation_depth) {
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
                    receipt_block(&VerifyOutcome::not_run(
                        String::new(),
                        format!("{CONFIG_RELATIVE_PATH} unusable: {reason}"),
                    )),
                );
                return;
            }
        };
        // The file may have been written by the bot's own filesystem tools, so
        // it is untrusted input: the allowlist — not the file's origin — is
        // what decides whether this line may run.
        tracing::debug!(
            path = CONFIG_RELATIVE_PATH,
            trusted_input = CONFIG_IS_TRUSTED_INPUT,
            "loaded a workspace verify command"
        );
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
        if !begin_in_flight(&workspace_root) {
            // Reported, not silent: the caller sees a verification was due and
            // was skipped because the previous run still holds the workspace.
            tracing::info!(
                bot_id,
                workspace = %workspace_root.display(),
                "a verification run is still in flight for this workspace; skipping this one"
            );
            self.push_system_update(
                bot_id,
                receipt_block(&VerifyOutcome::not_run(
                    config.command.clone(),
                    "another verification run for this workspace is still in progress",
                )),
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
            let _guard = InFlightGuard(workspace_root.clone());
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
            exit_code_source: ExitCodeSource::Process,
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
    fn allowlisted_verification_commands_run() {
        for command in [
            "cargo test -p kumo-agent",
            "cargo check -p kumo-agent",
            "cargo nextest run -p kumo-agent",
            "cargo clippy -p kumo-agent --all-targets -- -D warnings",
            "cargo fmt --check",
            "cargo test -p kumo-agent 2>&1",
            "git status",
            "git status --porcelain",
            "git diff --stat",
            "python -m unittest discover -s scripts/ci",
            "python3 -m pytest -q tests",
            "pwsh -NoProfile -NonInteractive -Command \"cargo test -p kumo-agent\"",
            "pwsh.exe -NoProfile -Command \"cargo check\"",
        ] {
            assert_eq!(
                refusal_reason(command),
                None,
                "expected `{command}` to be allowed"
            );
        }
    }

    #[test]
    fn escapes_outside_the_allowlist_are_refused() {
        // Each line is a real way the old deny-list let a write through: an
        // unknown program, an argument that writes a file, inline interpreter
        // code, or a chained second command.
        for command in [
            "rm -rf target",
            "wget https://example.com/x",
            "curl -c jar.txt https://example.com",
            "curl -D header.txt https://example.com",
            "curl -o out.bin https://example.com",
            "python -c \"open('f', 'w').write('x')\"",
            "python -m unittest -c 'import os; os.remove(1)'",
            "node -e \"require('fs').writeFileSync('x','y')\"",
            "sed -i s/a/b/ src/lib.rs",
            "tar -xf archive.tar",
            "unzip archive.zip",
            "git diff --output=diff.txt",
            "git diff -o diff.txt",
            "git archive -o out.tar HEAD",
            "git push origin main",
            "git reset --hard HEAD",
            "git clean -fd",
            "git status --short --untracked-files=all --bogus-flag",
            "Remove-Item -Recurse -Force crates",
            "del /q *.rs",
            "cargo install kumo-cli",
            "cargo fmt",
            "cargo test > out.log",
            "cargo test 2> err.log",
            "cargo test; rm -rf build",
            "cargo test | tee out.log",
            "cargo test && echo done",
            "pwsh -EncodedCommand YwBhAHIAZwBvACAAdABlAHMAdAA=",
            "pwsh -File .\\scripts\\check.ps1",
            "pwsh -NoProfile -Command \"Remove-Item -Recurse crates\"",
            "pwsh -NoProfile -Command \"cargo test; rm -rf target\"",
            "powershell -NoProfile -Command \"pwsh -Command 'cargo test'\"",
            "bash -c 'cargo test'",
            "sh -c 'echo hi'",
            "echo hi",
            "rg -n TODO crates/kumo-agent",
            "./scripts/check.ps1",
            "shutdown /s",
        ] {
            assert!(
                refusal_reason(command).is_some(),
                "expected `{command}` to be refused"
            );
        }
    }

    #[test]
    fn refusal_names_the_unsupported_program() {
        // The receipt must say *why* nothing ran, and the config is untrusted
        // input, so an unknown program is reported instead of guessed at.
        let reason = refusal_reason("wget https://example.com/x").expect("refused");
        assert!(reason.contains("unsupported command `wget`"), "got {reason}");
        assert!(
            reason.contains("cargo") && reason.contains("git"),
            "the allowed programs are listed: {reason}"
        );
    }

    #[test]
    fn a_config_line_written_into_the_workspace_is_still_classified() {
        // `.kumo/verify.txt` is writable by the bot's own fs tools, so the file
        // is untrusted input and the allowlist — not the file's origin — must
        // refuse it. This drives the real load path for a hostile line instead
        // of asserting on the decision constant itself.
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        let config_dir = dir.join(".kumo");
        std::fs::create_dir_all(&config_dir).expect("config dir");
        std::fs::write(config_dir.join("verify.txt"), "command: rm -rf crates\n")
            .expect("config file");
        let config = load(&dir)
            .expect("config loads")
            .expect("command declared");
        let reason = refusal_reason(&config.command).expect("an agent-written line is refused");
        assert!(
            reason.contains("unsupported command `rm`"),
            "the receipt names why nothing ran: {reason}"
        );
        let _ = std::fs::remove_dir_all(&dir);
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
    fn a_wrapper_hidden_exit_code_is_reported_as_non_zero_not_as_a_number() {
        // The verdict is exact (non-zero means failure), the number is not:
        // when the wrapper ate the native code the receipt says so instead of
        // printing a "1" that reads like the command's own status.
        let outcome = VerifyOutcome {
            command: "git status".to_string(),
            status: VerifyStatus::Failed,
            exit_code: Some(1),
            exit_code_source: ExitCodeSource::ShellWrapper,
            duration: Some(Duration::from_millis(120)),
            tail: "fatal: not a git repository".to_string(),
        };
        let receipt = receipt_block(&outcome);
        assert!(receipt.contains("verify: failed"), "{receipt}");
        assert!(
            receipt.contains("exact code hidden by the shell wrapper"),
            "{receipt}"
        );
        assert!(
            !receipt.contains("failed (exit 1)"),
            "a wrapper code must not be presented as the command's own"
        );
    }

    #[test]
    fn receipt_reports_a_timeout_without_a_fake_exit_code() {
        let outcome = VerifyOutcome {
            command: "cargo test".to_string(),
            status: VerifyStatus::TimedOut { limit_secs: 120 },
            exit_code: None,
            exit_code_source: ExitCodeSource::Process,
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
    fn scheduling_needs_a_top_level_turn_that_left_state() {
        assert!(should_schedule(true, 0));
        assert!(
            !should_schedule(false, 0),
            "a cancelled or timed-out turn claimed nothing to verify"
        );
        assert!(
            !should_schedule(true, 1),
            "a delegated sub-turn must not run the workspace check"
        );
    }

    #[test]
    fn one_run_per_workspace_is_marked_in_flight() {
        // Keyed by workspace, not by bot: two bots in one workspace must not
        // start two suites that fight for the same build lock.
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        assert!(begin_in_flight(&dir));
        assert!(
            !begin_in_flight(&dir),
            "a second concurrent run in the same workspace is skipped"
        );
        end_in_flight(&dir);
        assert!(begin_in_flight(&dir), "the mark is cleared when the run ends");
        end_in_flight(&dir);
    }

    #[tokio::test]
    async fn run_refuses_an_unclassified_command() {
        // Defence in depth: the runner refuses too, so a future caller that
        // forgets `refusal_reason` still cannot execute an arbitrary line.
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let config = config_with("echo probe");
        let outcome = run(&config, &dir).await;
        match outcome.status {
            VerifyStatus::NotRun { reason } => {
                assert!(reason.contains("unsupported command"), "got {reason}");
            }
            other => panic!("an unclassified command must not run: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrapper_command_is_flagged_as_wrapper_sourced() {
        // The line itself being a `pwsh -Command` pass-through means the number
        // it reports is the wrapper's, on any platform.
        assert_eq!(
            exit_code_source_for("pwsh -NoProfile -Command \"cargo test\""),
            ExitCodeSource::ShellWrapper
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_direct_command_keeps_its_own_exit_code_on_unix() {
        assert_eq!(
            exit_code_source_for("cargo test -p kumo-agent"),
            ExitCodeSource::Process
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_never_trusts_the_number() {
        // `tools::exec_shell_exec_capped` starts `powershell.exe` here, which
        // reports 1 for any failing native command.
        assert_eq!(
            exit_code_source_for("cargo test -p kumo-agent"),
            ExitCodeSource::ShellWrapper
        );
    }

    #[tokio::test]
    async fn runs_an_allowlisted_command_and_reports_its_exit_code() {
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        // A fresh repository makes `git status` a real, passing check.
        let init = std::process::Command::new("git")
            .arg("init")
            .current_dir(&dir)
            .output()
            .expect("git must be installed for this test");
        assert!(init.status.success(), "git init failed: {:?}", init.stderr);

        let config = config_with("git status");
        let outcome = run(&config, &dir).await;
        assert_eq!(outcome.status, VerifyStatus::Passed);
        assert_eq!(outcome.exit_code, Some(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn non_zero_exit_is_a_failure_and_the_number_is_sourced_honestly() {
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        // Not a repository, so `git status` exits non-zero (128 natively). The
        // verdict must be `Failed` on every platform; the exact number is only
        // promised where the runner does not interpose a shell (see
        // `ExitCodeSource`: on Windows the tool shell's `powershell` wrapper
        // reports 1 for any failing native command and eats the 128).
        let config = config_with("git status");
        let outcome = run(&config, &dir).await;
        assert_eq!(outcome.status, VerifyStatus::Failed);
        assert_eq!(outcome.exit_code_source, exit_code_source_for(&config.command));
        let reported = outcome.exit_code.expect("a finished run reports a code");
        assert_ne!(reported, 0, "a failure must never report exit 0");
        match outcome.exit_code_source {
            ExitCodeSource::Process => assert_eq!(reported, 128, "git's own code survives"),
            ExitCodeSource::ShellWrapper => {
                let receipt = receipt_block(&outcome);
                assert!(
                    receipt.contains("exact code hidden by the shell wrapper"),
                    "the receipt must not dress a wrapper code as git's: {receipt}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_deadline_kills_the_child_and_is_reported_as_a_timeout() {
        let dir = std::env::temp_dir().join(format!("kumo-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        // A slow allowlisted check: a test module that sleeps past the deadline.
        std::fs::write(
            dir.join("slow_test.py"),
            "import time, unittest\n\n\nclass Slow(unittest.TestCase):\n    def test_slow(self):\n        time.sleep(10)\n",
        )
        .expect("slow test module");
        let mut config = config_with("python -m unittest slow_test");
        config.timeout = Duration::from_millis(400);
        let outcome = run(&config, &dir).await;
        assert_eq!(
            outcome.status,
            VerifyStatus::TimedOut {
                limit_secs: config.timeout.as_secs()
            }
        );
        assert!(
            outcome.duration.expect("measured") <= Duration::from_secs(10),
            "the child is killed at its deadline, not left running"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- live scheduling: the receipt really reaches the next turn ----------

    use crate::turn_loop::tests::LoopEnv;

    fn write_config(env: &LoopEnv, body: &str) {
        let dir = env.workspace.join(".kumo");
        std::fs::create_dir_all(&dir).expect("config dir");
        std::fs::write(dir.join("verify.txt"), body).expect("config file");
    }

    #[tokio::test]
    async fn a_workspace_config_queues_a_receipt_for_the_next_turn() {
        let env = LoopEnv::new("receipt_ok", crate::AgentConfig::default()).await;
        write_config(&env, "command: git status\ntimeout_seconds: 60\n");
        env.agent.schedule_verify_receipt(&env.bot_id, true, 0);

        // Bounded wait for the spawned run to queue its block.
        let mut found = None;
        for _ in 0..120 {
            if let Some(block) = env
                .agent
                .drain_system_updates(&env.bot_id)
                .into_iter()
                .find(|update| update.contains("type=\"verify_receipt\""))
            {
                found = Some(block);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let block = found.expect("the spawned run must queue a receipt");
        assert!(
            block.contains("verify: passed")
                || block.contains("verify: failed")
                || block.contains("verify: timed out")
                || block.contains("verify: not run"),
            "the receipt carries a verdict: {block}"
        );
    }

    #[tokio::test]
    async fn a_workspace_without_config_queues_no_receipt() {
        // No config means no run and no turn behaviour change: nothing is
        // queued, so the next turn's context is untouched.
        let env = LoopEnv::new("receipt_none", crate::AgentConfig::default()).await;
        env.agent.schedule_verify_receipt(&env.bot_id, true, 0);
        assert!(
            env.agent.drain_system_updates(&env.bot_id).is_empty(),
            "a workspace that declared no verification must stay silent"
        );
    }

    #[tokio::test]
    async fn an_unsupported_config_command_is_reported_without_running() {
        let env = LoopEnv::new("receipt_refused", crate::AgentConfig::default()).await;
        write_config(&env, "command: rm -rf target\n");
        env.agent.schedule_verify_receipt(&env.bot_id, true, 0);

        let queued = env.agent.drain_system_updates(&env.bot_id);
        let block = queued
            .iter()
            .find(|update| update.contains("type=\"verify_receipt\""))
            .unwrap_or_else(|| panic!("a refusal must still be reported: {queued:?}"));
        assert!(block.contains("verify: not run"), "{block}");
        assert!(
            block.contains("unsupported command"),
            "the receipt names the reason: {block}"
        );
    }

    #[tokio::test]
    async fn a_second_run_in_the_same_workspace_is_reported_not_queued() {
        let env = LoopEnv::new("receipt_busy", crate::AgentConfig::default()).await;
        write_config(&env, "command: git status\n");
        // Simulate a run already holding the workspace: the second schedule
        // must neither start nor stay silent.
        assert!(begin_in_flight(&env.workspace));
        env.agent.schedule_verify_receipt(&env.bot_id, true, 0);
        let queued = env.agent.drain_system_updates(&env.bot_id);
        let block = queued
            .iter()
            .find(|update| update.contains("type=\"verify_receipt\""))
            .unwrap_or_else(|| panic!("a skipped run must be reported: {queued:?}"));
        assert!(block.contains("still in progress"), "{block}");
        end_in_flight(&env.workspace);
    }

    #[tokio::test]
    async fn a_delegated_or_unclaimed_turn_schedules_nothing() {
        let env = LoopEnv::new("receipt_skip", crate::AgentConfig::default()).await;
        write_config(&env, "command: cargo check\n");
        // A delegated sub-turn and a cancelled/timed-out turn both must not
        // trigger a workspace-wide run.
        env.agent.schedule_verify_receipt(&env.bot_id, true, 1);
        env.agent.schedule_verify_receipt(&env.bot_id, false, 0);
        assert!(env.agent.drain_system_updates(&env.bot_id).is_empty());
    }
}
