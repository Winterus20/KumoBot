use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use super::core::{cap_tool_output, DEFAULT_SHELL_TIMEOUT_SECS, DEFAULT_TOOL_OUTPUT_MAX_BYTES};
use super::filesystem::{resolve_workspace_path, utf8_safe_prefix_len};

// ---------------------------------------------------------------------------
// shell_exec
// ---------------------------------------------------------------------------

/// Structured result of a capped shell invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub timed_out: bool,
    pub duration_ms: u64,
}

/// Environment variables carried into tool shells. Everything else is dropped
/// by `Command::env_clear`; sensitive names are filtered even if allowlisted.
const SHELL_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "TMP",
    "TEMP",
    "PWD",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_NUMERIC",
    "LC_TIME",
    "TZ",
    "TERM",
    "COLORTERM",
    // Windows
    "SYSTEMROOT",
    "COMSPEC",
    "PATHEXT",
    "WINDIR",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMFILES",
    "PROGRAMDATA",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    // Toolchain locations (paths, never credentials)
    "CARGO_HOME",
    "RUSTUP_HOME",
];

/// Returns true when an environment variable name looks like a credential.
pub fn is_sensitive_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    if upper == "KUMO_MASTER_KEY" {
        return true;
    }
    const MARKERS: &[&str] = &[
        "SECRET",
        "TOKEN",
        "KEY",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "AUTH",
    ];
    MARKERS.iter().any(|marker| upper.contains(marker))
}

/// The explicit allowlist of inherited environment variables for tool shells.
pub fn sanitized_shell_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = Vec::new();
    for (key, value) in std::env::vars_os() {
        let Some(key) = key.to_str() else {
            continue;
        };
        if is_sensitive_env_name(key) {
            continue;
        }
        if !SHELL_ENV_ALLOWLIST
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(key))
        {
            continue;
        }
        env.push((key.to_string(), value.to_string_lossy().into_owned()));
    }
    env
}

// ---------------------------------------------------------------------------
// Credential-path airlock
// ---------------------------------------------------------------------------
//
// The filesystem tools are pinned to the workspace, but `shell_exec` runs a free
// shell: before this airlock, `cat ~/.ssh/id_rsa` was an ordinary allowed call
// and its contents landed in the transcript. The check below is a *string*
// match on the command. It is applied on every dispatch — including dispatches
// the approval gate already granted — so an approval can never lift it.
//
// It matches path *components*, never substrings: `~/.sshnotes` and
// `docs/x.ssh` are unrelated names, and a commit message that mentions
// `~/.ssh` is not a path. Three rules keep that from becoming a bypass:
//
// - A quoted argument is one word, and a word that *ends* with a store name is
//   prose — unless a shell interpreter precedes it. `bash -c "tar -cf - ~/.ssh"`
//   is shell code, so the prose exemption is withdrawn once `sh`, `bash`,
//   `pwsh`, `powershell`, `cmd`, `wsl` or `eval` appears earlier in the command.
// - Read-only searchers (`rg`, `grep`, `git grep`, `git log -S`) take a *pattern*
//   argument that reads no file, so `rg ".ssh" docs/` is not a credential read.
//   The exemption covers that one argument only; a file argument
//   (`rg -f ~/.ssh/id_rsa`) is still checked.
// - `` ` `` (PowerShell) and `^` (cmd) are escape characters, not separators,
//   and are stripped: `~/.a`ws/credentials` is `~/.aws/credentials`.
//
// What stays outside a command-string heuristic (documented, never silently
// assumed clean): variable indirection (`cat $KEYFILE`), names rebuilt at
// runtime by the command itself, `curl --resolve` / `Host:` overrides, decimal
// and IPv6 spellings of a metadata address, non-ASCII spellings of a component,
// and encoded payloads (`-EncodedCommand`). Programs that resolve their own
// configuration (`git`, `gh`, `kubectl`, `ssh`) never name the file, so they
// keep working; the guarantee is that a credential path written out as a path
// in the command is refused.

/// Directories that hold credentials wherever they appear. One matching
/// component is enough: the whole directory is sensitive, not just the file a
/// caller happened to name.
const SECRET_DIR_COMPONENTS: &[&str] = &[".ssh", ".aws", ".azure", ".kube", ".gnupg", ".docker"];

/// Credential files that are sensitive wherever they live.
const SECRET_FILE_NAMES: &[&str] = &[
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "id_xmss",
    ".netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
    ".pgpass",
];

/// Stores that only count as a unit. `gcloud` on its own is also the CLI name,
/// so a bare component match would refuse `gcloud auth list`; the label is the
/// path it stands for and is what the refusal message reports.
const SECRET_COMPONENT_SEQUENCES: &[(&str, &[&str])] = &[
    (".config/gcloud", &[".config", "gcloud"]),
    (".config/opencode/auth.json", &[".config", "opencode", "auth.json"]),
    (".config/gh/hosts.yml", &[".config", "gh", "hosts.yml"]),
    (".cargo/credentials.toml", &[".cargo", "credentials.toml"]),
    ("appdata/roaming/gcloud", &["appdata", "roaming", "gcloud"]),
    ("appdata/local/gcloud", &["appdata", "local", "gcloud"]),
];

/// Shells whose quoted argument is *code*, not prose. Once one of these appears
/// earlier in the command, a quoted path inside the argument stops being a
/// mention and becomes an invocation (`powershell -Command "Get-Content ~/.ssh"`).
const SHELL_INTERPRETERS: &[&str] = &["sh", "bash", "zsh", "pwsh", "powershell", "cmd", "wsl", "eval"];

/// Indirection through the environment that resolves to a shell.
const SHELL_INTERPRETER_VARS: &[&str] = &["$shell", "${shell}", "$comspec", "%comspec%", "$env:comspec"];

/// Read-only searchers. Their pattern argument is a search expression, so a
/// component there is a needle; the paths they walk are still checked.
const SEARCH_COMMANDS: &[&str] = &[
    "rg",
    "grep",
    "egrep",
    "fgrep",
    "ag",
    "ack",
    "findstr",
    "select-string",
];

/// Flags whose *next* argument is the search pattern (`grep -e PATTERN`).
const SEARCH_PATTERN_FLAGS: &[&str] = &["-e", "--regexp", "-pattern", "--pattern"];

/// Flags whose *next* argument is a file holding patterns: that file is read,
/// so no exemption applies and every following argument is checked.
const SEARCH_PATTERN_FILE_FLAGS: &[&str] = &["-f", "--file"];

/// Instance-metadata endpoints that answer with cloud credentials (IMDS v1 on
/// AWS, GCE metadata, Alibaba Cloud).
const CLOUD_METADATA_HOSTS: &[&str] = &[
    "169.254.169.254",
    "metadata.google.internal",
    "100.100.100.200",
];

/// Path prefixes standing in for a home directory. Matching only needs the
/// trailing components, so `%USERPROFILE%\.ssh\id_rsa` is caught either way; the
/// expansion exists for the AppData form, where the meaningful component
/// (`gcloud`) sits behind a variable that is not spelled as a path. Entries are
/// lower-case because [`normalize_command`] lower-cases first.
const HOME_PATH_EXPANSIONS: &[(&str, &str)] = &[
    ("%userprofile%", "~"),
    ("%homepath%", "~"),
    ("%home%", "~"),
    ("%appdata%", "~/appdata/roaming"),
    ("%localappdata%", "~/appdata/local"),
    ("$env:userprofile", "~"),
    ("$env:appdata", "~/appdata/roaming"),
    ("$env:localappdata", "~/appdata/local"),
    ("${userprofile}", "~"),
    ("${home}", "~"),
    ("$home", "~"),
];

/// One shell word: quote characters removed and separators already normalised.
#[derive(Debug, Default)]
struct ShellWord {
    text: String,
    /// True when the word itself holds whitespace, i.e. the whitespace was
    /// quoted or escaped instead of splitting the command. A word like that is
    /// a single argument, which is what makes prose possible.
    has_inner_space: bool,
}

/// Lower-cases with ASCII rules only and folds `\` onto `/`.
///
/// The comparison key must never go through a locale-aware or Unicode case
/// folding: a Turkish `İ` folded to `i`+U+0307 would make an ASCII catalog entry
/// stop matching, which is a silent fail-open. ASCII-only folding catches
/// `.SSH`; non-ASCII spellings of the same component are documented as outside
/// this heuristic's coverage rather than silently accepted as clean.
fn normalize_command(command: &str) -> String {
    let mut normalized = command.to_ascii_lowercase().replace('\\', "/");
    for &(from, to) in HOME_PATH_EXPANSIONS {
        if normalized.contains(from) {
            normalized = normalized.replace(from, to);
        }
    }
    normalized
}

/// Splits a normalised command into words, keeping quoted spans together.
///
/// `` ` `` (PowerShell) and `^` (cmd) escape the next character instead of
/// splitting it, so they are consumed and the character they cover joins the
/// word literally: `~/.a`ws/credentials` must read as one path, not as a
/// fragment the matcher never sees.
fn shell_words(normalized: &str) -> Vec<ShellWord> {
    let mut words: Vec<ShellWord> = Vec::new();
    let mut current: Option<ShellWord> = None;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in normalized.chars() {
        if escaped {
            escaped = false;
            let word = current.get_or_insert_with(ShellWord::default);
            if c.is_whitespace() {
                word.has_inner_space = true;
            }
            word.text.push(c);
            continue;
        }
        if c == '`' || c == '^' {
            escaped = true;
            current.get_or_insert_with(ShellWord::default);
            continue;
        }
        match quote {
            Some(open) => {
                if c == open {
                    quote = None;
                } else {
                    let word = current.get_or_insert_with(ShellWord::default);
                    if c.is_whitespace() {
                        word.has_inner_space = true;
                    }
                    word.text.push(c);
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                    // An empty quoted string still belongs to the word.
                    current.get_or_insert_with(ShellWord::default);
                } else if c.is_whitespace() || is_shell_separator(c) {
                    if let Some(word) = current.take() {
                        words.push(word);
                    }
                } else {
                    current.get_or_insert_with(ShellWord::default).text.push(c);
                }
            }
        }
    }
    if let Some(word) = current.take() {
        words.push(word);
    }
    words
}

/// Characters that end a word in both POSIX shells and PowerShell command lines.
///
/// Deliberately absent: `` ` `` and `^`, which escape rather than separate (see
/// [`shell_words`]).
fn is_shell_separator(c: char) -> bool {
    matches!(c, ';' | '|' | '&' | '(' | ')' | '<' | '>' | ',')
}

/// True when a word invokes a shell, so everything after it is shell code.
fn is_interpreter_word(word: &ShellWord) -> bool {
    let name = word
        .text
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word.text.as_str());
    let name = name.strip_suffix(".exe").unwrap_or(name);
    SHELL_INTERPRETERS
        .iter()
        .any(|interpreter| *interpreter == name)
        || SHELL_INTERPRETER_VARS
            .iter()
            .any(|variable| *variable == name)
}

/// Index of the word that is a read-only searcher's *pattern*, when the command
/// is one. That one argument reads no file, so it is exempt from the catalog;
/// every other argument of the same command is checked normally.
fn search_pattern_word(words: &[ShellWord]) -> Option<usize> {
    let first = words.first()?.text.as_str();
    let name = first.rsplit(['/', '\\']).next().unwrap_or(first);
    let mut index = 1usize;
    let mut pickaxe = false;
    if !SEARCH_COMMANDS.iter().any(|command| *command == name) {
        if name != "git" {
            return None;
        }
        match words.get(1).map(|word| word.text.as_str()) {
            // `git grep <pattern>` reads the tree, not the pattern as a path.
            Some("grep") => index = 2,
            // `git log -S <pattern>` / `-G` are the pickaxe forms.
            Some("log") => {
                pickaxe = true;
                index = 2;
            }
            _ => return None,
        }
    }

    while index < words.len() {
        let text = words[index].text.as_str();
        if text == "--" {
            return Some(index + 1);
        }
        if !text.starts_with('-') {
            return Some(index);
        }
        if SEARCH_PATTERN_FILE_FLAGS.iter().any(|flag| *flag == text) {
            // Patterns come from a file, which is read: no exemption at all.
            return None;
        }
        if SEARCH_PATTERN_FLAGS.iter().any(|flag| *flag == text) {
            return Some(index + 1);
        }
        if pickaxe && matches!(text, "-s" | "-g") {
            return Some(index + 1);
        }
        index += 1;
    }
    None
}

/// Returns the catalog entry a command collides with, if any.
///
/// Pure and total: it either names an entry or reports none, and it never
/// reports the command text, so callers can log the verdict without echoing an
/// argument (which may itself carry a secret value).
fn find_secret_path_violation(command: &str) -> Option<&'static str> {
    let normalized = normalize_command(command);
    let words = shell_words(&normalized);
    let pattern_index = search_pattern_word(&words);
    let mut interpreter_context = false;
    for (index, word) in words.iter().enumerate() {
        if is_interpreter_word(word) {
            interpreter_context = true;
        }
        if Some(index) == pattern_index {
            continue;
        }
        if let Some(found) = word_violation(word, !interpreter_context) {
            return Some(found);
        }
    }
    None
}

/// Classifies one word. `allow_prose` is false inside an interpreter argument, where
/// a quoted path is code rather than a mention.
fn word_violation(word: &ShellWord, allow_prose: bool) -> Option<&'static str> {
    let segments: Vec<&str> = word.text.split('/').collect();

    for segment in segments.iter().copied() {
        // A URL keeps the host behind optional `user:password@` credentials and
        // in front of `:port`. Overrides that a heuristic cannot see — `curl
        // --resolve`, a manual `Host:` header, decimal or IPv6 spellings — are
        // listed in the section comment.
        let host = segment.rsplit_once('@').map_or(segment, |(_, host)| host);
        let host = host.split_once(':').map_or(host, |(head, _)| head);
        let host = host.trim_end_matches(&['.', ',', ';', ')', ']', '"', '\''][..]);
        if let Some(found) = CLOUD_METADATA_HOSTS.iter().copied().find(|h| *h == host) {
            return Some(found);
        }
    }

    for (index, segment) in segments.iter().copied().enumerate() {
        // Prose tail: a quoted argument that *ends* with a store name names it
        // without reaching it, and reading a file needs a segment after the
        // directory. A path component followed by `/` is not prose and stays
        // refused, which is the case that would otherwise open a bypass. Inside
        // an interpreter argument there is no prose at all.
        if index + 1 == segments.len() && word.has_inner_space && allow_prose {
            continue;
        }
        if let Some(found) = SECRET_DIR_COMPONENTS
            .iter()
            .copied()
            .find(|component| *component == segment)
        {
            return Some(found);
        }
        if let Some(found) = SECRET_FILE_NAMES
            .iter()
            .copied()
            .find(|name| *name == segment)
        {
            return Some(found);
        }
        for &(label, sequence) in SECRET_COMPONENT_SEQUENCES {
            let end = index + sequence.len();
            if end <= segments.len() && &segments[index..end] == sequence {
                return Some(label);
            }
        }
    }

    None
}

/// Fails closed when `command` spells out a credential path or a metadata
/// endpoint.
///
/// It runs on every dispatch, including dispatches the approval gate already
/// granted, so an approval is never a way past it.
pub(crate) fn check_secret_paths(command: &str) -> Result<(), String> {
    let Some(path) = find_secret_path_violation(command) else {
        return Ok(());
    };
    tracing::warn!(
        secret_path = path,
        "shell: refused a command that references a credential path"
    );
    Err(format!(
        "shell_exec refused: the command references '{path}', a credential path (or cloud metadata endpoint) that is never read through a shell. This check also runs after an approval was granted, and an approval cannot lift it. If the command does not need that path, rewrite it so the path does not appear: use the workspace copy of the value, let the tool resolve its own configuration internally (git, gh, kubectl and ssh read their credentials without naming them), or pass only the values the command needs."
    ))
}

/// Backwards-compatible wrapper around [`exec_shell_exec_capped`] using the
/// default timeout and output budget.
///
/// Both streams are capped at half the budget so the serialized result (which
/// carries `stdout` and `stderr` plus JSON framing and markers) still fits in
/// [`super::DEFAULT_TOOL_OUTPUT_MAX_BYTES`].
/// Fixed-budget wrapper used by tests and embedders; the dispatcher calls the capped form
/// with the timeout from `AgentConfig`.
#[allow(dead_code)]
pub async fn exec_shell_exec(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let budget = DEFAULT_TOOL_OUTPUT_MAX_BYTES;
    // Reserve room for JSON framing and one marker per stream.
    let per_stream = budget.saturating_sub(1024).max(2) / 2;
    let output = exec_shell_exec_capped(
        workspace_root,
        args,
        Duration::from_secs(DEFAULT_SHELL_TIMEOUT_SECS),
        per_stream,
    )
    .await?;
    Ok(shell_output_to_json_capped(
        &output,
        budget,
        Some(Duration::from_secs(DEFAULT_SHELL_TIMEOUT_SECS)),
    ))
}

/// Serializes a [`ShellOutput`] into the JSON tool result shape, echoing the deadline that
/// actually applied.
///
/// A request above the ceiling is clamped, so without this field the model would reason
/// about a timeout value that never took effect — the failure mode observed in Claude Code,
/// where clamping is silent and only a telemetry event records it.
pub fn shell_output_to_json(output: &ShellOutput, applied: Option<Duration>) -> String {
    let mut value = json!({
        "exit_code": output.exit_code,
        "success": output.exit_code == 0 && !output.timed_out,
        "stdout": output.stdout,
        "stderr": output.stderr,
        "truncated": output.truncated,
        "timed_out": output.timed_out,
        "duration_ms": output.duration_ms,
    });

    if let Some(obj) = value.as_object_mut() {
        if let Some(applied) = applied {
            obj.insert(
                "timeout_applied_seconds".to_string(),
                json!(applied.as_secs()),
            );
        }
        // Steer the next action: a timeout is a deadline the caller chose, not evidence
        // that the command is broken.
        obj.insert(
            "next".to_string(),
            json!(if output.timed_out {
                "The command was killed at its deadline. If it needed longer, call again with a larger timeout_seconds (a ceiling applies) or on_timeout=\"background\". Before re-running, check whether the killed command left a partial file, a held lock, or a half-written build directory."
            } else if output.exit_code == 0 {
                "Finished within its deadline."
            } else {
                "Finished with a non-zero exit code. Read stderr before changing anything."
            }),
        );
    }

    value.to_string()
}

/// Like [`shell_output_to_json`] but guarantees the result fits `budget` by
/// shrinking the streams *before* serialization, so the returned string stays
/// parseable JSON (and each shrunk stream carries its own truncation marker).
pub fn shell_output_to_json_capped(
    output: &ShellOutput,
    budget: usize,
    applied: Option<Duration>,
) -> String {
    let full = shell_output_to_json(output, applied);
    if full.len() <= budget {
        return full;
    }
    let mut limit = output.stdout.len().max(output.stderr.len());
    loop {
        limit /= 2;
        let shrunk = ShellOutput {
            stdout: cap_tool_output(output.stdout.clone(), limit),
            stderr: cap_tool_output(output.stderr.clone(), limit),
            truncated: output.truncated
                || output.stdout.len() > limit
                || output.stderr.len() > limit,
            ..output.clone()
        };
        let text = shell_output_to_json(&shrunk, applied);
        if text.len() <= budget {
            return text;
        }
        if limit < 512 {
            // JSON escaping (e.g. NUL -> "\\u0000") can outgrow the raw bytes,
            // so fall back to a marker-only result that is certainly parseable.
            return shell_output_to_json(
                &ShellOutput {
                    stdout: String::new(),
                    stderr: format!(
                        "[output omitted: stdout and stderr exceeded the {budget}-byte tool budget even after truncation. Redirect output to a file (e.g. `cmd > out.log 2>&1`) and read it with fs_read using a line range.]"
                    ),
                    truncated: true,
                    ..output.clone()
                },
                applied,
            );
        }
    }
}

#[derive(Debug, Default, Clone)]
struct CappedOutput {
    text: String,
    truncated: bool,
}

/// Runs a shell command with incremental, byte-capped output collection and a
/// hard timeout that kills the whole process group.
pub async fn exec_shell_exec_capped(
    workspace_root: &Path,
    args: &Value,
    timeout: Duration,
    max_output_bytes: usize,
) -> Result<ShellOutput, String> {
    let command = args
        .get("command")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "shell_exec requires non-empty string 'command'".to_string())?;

    // Fail-closed floor: refuse credential paths before anything is spawned. The
    // approval gate may already have granted this call; the airlock does not
    // care, an approval cannot lift it.
    check_secret_paths(command)?;

    let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
        Some(rel) if !rel.trim().is_empty() => resolve_workspace_path(workspace_root, rel)?,
        _ => workspace_root.to_path_buf(),
    };

    let max_output_bytes = max_output_bytes.max(1);
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", command]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    cmd.current_dir(&cwd);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);
    cmd.env_clear();
    for (key, value) in sanitized_shell_env() {
        cmd.env(key, value);
    }
    #[cfg(unix)]
    {
        // New process group so a timeout can kill grandchildren too.
        cmd.process_group(0);
    }

    let started = Instant::now();
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn shell command: {e}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "failed to capture shell stdout".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "failed to capture shell stderr".to_string())?;

    // Drain both pipes concurrently so the child never blocks on a full pipe.
    let stdout_task = tokio::spawn(drain_capped(stdout, max_output_bytes));
    let stderr_task = tokio::spawn(drain_capped(stderr, max_output_bytes));

    let mut timed_out = false;
    let mut exit_status: Option<std::process::ExitStatus> = None;
    match tokio::time::timeout(timeout, child.wait()).await {
        Ok(status) => {
            exit_status =
                Some(status.map_err(|e| format!("failed to wait for shell command: {e}"))?);
        }
        Err(_) => {
            timed_out = true;
            kill_child_tree(&mut child).await;
        }
    }

    let duration_ms = started.elapsed().as_millis() as u64;
    // Pipes are closed now (child reaped / group killed), so draining ends at
    // EOF; the grace period only guards against a straggler that inherited the
    // pipe (e.g. `daemon &`) and would otherwise hang the tool call.
    let drain_grace = Duration::from_secs(2);
    let mut out = join_drain(stdout_task, drain_grace, "stdout").await;
    let err = join_drain(stderr_task, drain_grace, "stderr").await;

    if out.truncated {
        out.text
            .push_str(&stream_truncation_marker("stdout", max_output_bytes));
    }
    let mut stderr_out = err.text;
    if err.truncated {
        stderr_out.push_str(&stream_truncation_marker("stderr", max_output_bytes));
    }
    if timed_out {
        if !stderr_out.is_empty() {
            stderr_out.push('\n');
        }
        stderr_out.push_str(&format!(
            "[timed out after {duration_ms} ms; the command and its child processes were killed]"
        ));
    }

    let exit_code = exit_status.and_then(|status| status.code()).unwrap_or(-1);

    Ok(ShellOutput {
        exit_code,
        stdout: out.text,
        stderr: stderr_out,
        truncated: out.truncated || err.truncated,
        timed_out,
        duration_ms,
    })
}

async fn join_drain(
    task: tokio::task::JoinHandle<std::io::Result<CappedOutput>>,
    grace: Duration,
    stream: &str,
) -> CappedOutput {
    match tokio::time::timeout(grace, task).await {
        Ok(Ok(Ok(output))) => output,
        Ok(Ok(Err(err))) => {
            tracing::warn!(%err, stream, "shell_exec: failed to read {stream}");
            CappedOutput::default()
        }
        Ok(Err(join_err)) => {
            tracing::warn!(%join_err, stream, "shell_exec: drain task failed");
            CappedOutput::default()
        }
        Err(_) => CappedOutput {
            text: format!("[{stream} still open after the command exited; reader abandoned]"),
            truncated: false,
        },
    }
}

pub(crate) fn stream_truncation_marker(stream: &str, cap: usize) -> String {
    format!(
        "\n\n[truncated: {stream} capped at {cap} bytes; the remaining output was discarded. Redirect output to a file (e.g. `cmd > out.log 2>&1`) and read it with fs_read using a line range.]"
    )
}

/// Reads a child pipe to EOF, keeping at most `cap` bytes and draining the rest
/// so the child never blocks on a full pipe.
async fn drain_capped<R>(mut reader: R, cap: usize) -> std::io::Result<CappedOutput>
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut buf = [0u8; 8192];
    let mut kept: Vec<u8> = Vec::with_capacity(cap.min(64 * 1024));
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buf).await?;
        if read == 0 {
            break;
        }
        let room = cap.saturating_sub(kept.len());
        if room == 0 {
            truncated = true;
            continue;
        }
        let take = room.min(read);
        kept.extend_from_slice(&buf[..take]);
        if take < read {
            truncated = true;
        }
    }

    // Trim a sequence the cap chopped in half, then decode lossily so real
    // invalid/binary bytes still render (as U+FFFD) instead of dropping the rest.
    if truncated {
        kept.truncate(utf8_safe_prefix_len(&kept));
    }
    let text = String::from_utf8_lossy(&kept).into_owned();
    Ok(CappedOutput { text, truncated })
}

async fn kill_child_tree(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // Negative pid targets the whole process group created by process_group(0).
        let target = format!("-{pid}");
        let mut sent = false;
        for kill_bin in ["/bin/kill", "/usr/bin/kill", "kill"] {
            if Command::new(kill_bin)
                .args(["-KILL", "--", target.as_str()])
                .stderr(Stdio::null())
                .status()
                .await
                .is_ok_and(|status| status.success())
            {
                sent = true;
                break;
            }
        }
        if !sent {
            tracing::warn!(
                pid,
                "shell_exec: process-group kill failed; only the direct child will die"
            );
        }
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

#[cfg(test)]
mod airlock_tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    /// A catalog key is a lower-case ASCII path component (or host). Anything
    /// else would be unreachable once the command is normalised, so the
    /// catalog is locked to that shape.
    fn is_catalog_key(key: &str) -> bool {
        !key.is_empty()
            && key.is_ascii()
            && key == key.to_ascii_lowercase()
            && !key
                .chars()
                .any(|c| c.is_whitespace() || c == '\\' || c == '"' || c == '\'')
    }

    #[test]
    fn ordinary_build_commands_are_not_refused() {
        for command in [
            "cargo test -p kumo-agent",
            "cargo nextest run -p kumo-agent --no-fail-fast",
            "cargo clippy --workspace --all-targets -- -D warnings",
            "git log --oneline -3",
            "git status --short",
            "git diff --stat HEAD~1",
            "rg --files-with-matches secret crates/",
            "rg ssh docs/",
            "ls .github/workflows",
            "gcloud auth list",
            "kubectl get pods",
            "Get-ChildItem -Recurse -Filter *.rs",
            "echo hello",
        ] {
            assert_eq!(
                find_secret_path_violation(command),
                None,
                "must keep working: {command}"
            );
        }
    }

    #[test]
    fn names_that_only_resemble_a_component_are_not_refused() {
        for command in [
            "cat ~/.sshnotes",
            "cat docs/x.ssh",
            "cat ~/.ssh-config",
            "cat ~/.kubectl",
            "rg '.sshd' /etc/sshd_config",
            "cat ~/.dockerized",
            // The DoD case: prose that names a store without touching it.
            "git commit -m 'docs: mention ~/.ssh rotation'",
            "git commit -m \"notes about .netrc files\"",
            "git commit -m \"docs: ~/.ssh\"",
        ] {
            assert_eq!(
                find_secret_path_violation(command),
                None,
                "must not be a false positive: {command}"
            );
        }
    }

    /// Red case for the wrapper bypass: a quoted argument that follows a shell
    /// interpreter is code, so the prose exemption must not apply to it.
    #[test]
    fn interpreter_wrappers_do_not_launder_a_credential_path() {
        for (command, expected) in [
            ("bash -c \"tar -cf - ~/.ssh\"", ".ssh"),
            ("powershell -Command \"Get-Content ~/.ssh\"", ".ssh"),
            ("bash -c \"cat $HOME/.ssh\"", ".ssh"),
            ("sh -c \"ls ~/.ssh\"", ".ssh"),
            ("pwsh -c \"Get-ChildItem ~/.ssh\"", ".ssh"),
            ("cmd /c \"type %USERPROFILE%\\.ssh\"", ".ssh"),
            ("wsl cat ~/.ssh", ".ssh"),
            ("eval \"tar -cf - ~/.ssh\"", ".ssh"),
            ("sh -c \"cat ~/.aws\"", ".aws"),
            ("bash -lc \"cat ~/.kube\"", ".kube"),
        ] {
            assert_eq!(
                find_secret_path_violation(command),
                Some(expected),
                "a wrapper must not hide {expected}: {command}"
            );
        }
    }

    /// Red case for the escape bypass: backtick (PowerShell) and caret (cmd)
    /// escape the next character, so a name split by them is still a path.
    #[test]
    fn escaped_components_are_read_as_one_path() {
        for (command, expected) in [
            ("type ~/.a`ws/credentials", ".aws"),
            ("cat ~/.k`ube/config", ".kube"),
            ("Write-Output \"~/.s`sh/id_rsa\"", ".ssh"),
            ("cat ~/.ss`h", ".ssh"),
            ("type %USERPROFILE%/.a^ws/credentials", ".aws"),
            ("cat ~/.k^ube", ".kube"),
        ] {
            assert_eq!(
                find_secret_path_violation(command),
                Some(expected),
                "an escaped name must not slip through: {command}"
            );
        }
    }

    /// Red case for the false positive: a read-only searcher's pattern argument
    /// is a needle, and the paths it walks stay checked.
    #[test]
    fn search_patterns_are_exempt_but_search_files_are_not() {
        for command in [
            "rg \".ssh\" docs/",
            "rg id_rsa",
            "grep -r '.ssh' crates/",
            "grep -e .netrc -r docs/",
            "git grep id_rsa",
            "git log -S id_rsa --oneline",
            "select-string -pattern .netrc -path docs/",
        ] {
            assert_eq!(
                find_secret_path_violation(command),
                None,
                "a search needle is not a credential read: {command}"
            );
        }
        for (command, expected) in [
            ("rg -f ~/.ssh/id_rsa docs/", ".ssh"),
            ("rg --file ~/.ssh/id_rsa", ".ssh"),
            ("rg id_rsa ~/.ssh/id_rsa", ".ssh"),
            ("grep -r key ~/.aws/credentials", ".aws"),
        ] {
            assert_eq!(
                find_secret_path_violation(command),
                Some(expected),
                "a file argument is still read: {command}"
            );
        }
    }

    #[test]
    fn credential_paths_are_refused() {
        for (command, expected) in [
            ("cat ~/.ssh/id_rsa", ".ssh"),
            ("cat \"~/.ssh/id_rsa\"", ".ssh"),
            ("type %USERPROFILE%\\.aws\\credentials", ".aws"),
            ("Get-Content $env:USERPROFILE\\.npmrc", ".npmrc"),
            ("Get-Content .netrc", ".netrc"),
            ("cat ~/.kube/config", ".kube"),
            ("ls -la ~/.gnupg", ".gnupg"),
            ("ls ~/.docker/config.json", ".docker"),
            ("cat ~/.azure/accessTokens.json", ".azure"),
            ("cat ~/.pypirc", ".pypirc"),
            ("cat ~/.git-credentials", ".git-credentials"),
            (
                "cat ~/.config/gcloud/application_default_credentials.json",
                ".config/gcloud",
            ),
            (
                "cat \"$env:APPDATA/gcloud/credentials.db\"",
                "appdata/roaming/gcloud",
            ),
            ("cat ~/.ssh/id_ed25519", ".ssh"),
            ("Copy-Item \"C:\\Users\\me\\.ssh\\id_rsa\" .", ".ssh"),
            ("cat ~/.ssh/id_rsa > /tmp/key.txt 2>&1", ".ssh"),
            ("cd ~ && cat .ssh/id_rsa", ".ssh"),
            ("bash -c \"cat ~/.ssh/id_rsa\"", ".ssh"),
            ("xargs -a ~/.ssh/known_hosts", ".ssh"),
            ("CAT ~/.SSH/ID_RSA", ".ssh"),
            ("cat ~/.ssh/İD_RSA", ".ssh"),
        ] {
            assert_eq!(
                find_secret_path_violation(command),
                Some(expected),
                "expected {expected} to be refused: {command}"
            );
        }
    }

    #[test]
    fn cloud_metadata_endpoints_are_refused() {
        for (command, expected) in [
            (
                "curl http://169.254.169.254/latest/meta-data/iam/security-credentials/",
                "169.254.169.254",
            ),
            (
                "curl -H 'Metadata-Flavor: Google' http://metadata.google.internal/computeMetadata/v1/",
                "metadata.google.internal",
            ),
            (
                "curl http://100.100.100.200/latest/meta-data/",
                "100.100.100.200",
            ),
            (
                "curl http://169.254.169.254:80/latest/meta-data/",
                "169.254.169.254",
            ),
            (
                "Invoke-RestMethod -Uri 'http://metadata.google.internal.'",
                "metadata.google.internal",
            ),
            // Credentials in front of the host (`user:pass@host`) must not hide it.
            (
                "curl http://user:pass@169.254.169.254/latest/meta-data/",
                "169.254.169.254",
            ),
            (
                "curl 'http://user:pass@100.100.100.200/latest/meta-data/'",
                "100.100.100.200",
            ),
        ] {
            assert_eq!(
                find_secret_path_violation(command),
                Some(expected),
                "expected {expected} to be refused: {command}"
            );
        }
    }

    #[test]
    fn prose_is_exempt_only_while_the_component_is_not_a_path() {
        // Ending a quoted argument with a store name names it; it does not read it.
        assert_eq!(
            find_secret_path_violation("git commit -m \"docs: ~/.ssh\""),
            None
        );
        // A component followed by `/` is a path even inside prose: exempting it
        // would reopen the bypass the airlock exists to close.
        assert_eq!(
            find_secret_path_violation("git commit -m \"docs: ~/.ssh/id_rsa\""),
            Some(".ssh")
        );
    }

    #[test]
    fn catalog_is_well_formed_and_every_entry_is_detected() {
        for component in SECRET_DIR_COMPONENTS {
            assert!(is_catalog_key(component), "bad catalog key: {component}");
            let command = format!("cat ~/{component}/probe");
            assert_eq!(
                find_secret_path_violation(&command),
                Some(*component),
                "catalog entry is unreachable: {command}"
            );
        }
        for name in SECRET_FILE_NAMES {
            assert!(is_catalog_key(name), "bad catalog key: {name}");
            let command = format!("cat ~/{name}");
            assert_eq!(
                find_secret_path_violation(&command),
                Some(*name),
                "catalog entry is unreachable: {command}"
            );
        }
        for &(label, sequence) in SECRET_COMPONENT_SEQUENCES {
            assert_eq!(sequence.join("/"), label, "label must name the path");
            assert!(
                sequence.iter().all(|component| is_catalog_key(component)),
                "bad catalog key in {label}"
            );
            let command = format!("cat ~/{label}/probe");
            assert_eq!(
                find_secret_path_violation(&command),
                Some(label),
                "catalog entry is unreachable: {command}"
            );
        }
        for host in CLOUD_METADATA_HOSTS {
            assert!(is_catalog_key(host), "bad catalog key: {host}");
            let command = format!("curl http://{host}/latest");
            assert_eq!(
                find_secret_path_violation(&command),
                Some(*host),
                "catalog entry is unreachable: {command}"
            );
        }

        let mut keys: Vec<&str> = SECRET_DIR_COMPONENTS.to_vec();
        keys.sort_unstable();
        let unique = keys.len();
        keys.dedup();
        assert_eq!(
            unique,
            keys.len(),
            "duplicate directory entry in the catalog"
        );
    }

    #[test]
    fn refusal_names_the_path_and_never_echoes_the_command() {
        let err = check_secret_paths("cat ~/.ssh/id_rsa").expect_err("must refuse");
        assert!(err.contains("'.ssh'"), "the path must be named: {err}");
        assert!(
            err.contains("rewrite it so the path does not appear"),
            "the message must steer the next attempt: {err}"
        );
        assert!(
            err.contains("approval cannot lift it"),
            "the message must state that approval does not apply: {err}"
        );
        assert!(
            !err.contains("id_rsa"),
            "the message must not echo the command: {err}"
        );
        assert!(
            check_secret_paths("echo hello").is_ok(),
            "an ordinary command must pass"
        );
    }

    #[tokio::test]
    async fn shell_exec_refuses_a_credential_path_before_spawning() {
        let root = std::env::temp_dir().join(format!("kumo_airlock_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();

        let err = exec_shell_exec_capped(
            &root,
            &json!({ "command": "cat ~/.ssh/id_rsa" }),
            Duration::from_secs(5),
            4096,
        )
        .await
        .expect_err("the airlock must refuse before spawning");
        assert!(err.contains(".ssh"), "got {err}");
        assert!(!err.contains("id_rsa"), "no command echo: {err}");

        let out = exec_shell_exec_capped(
            &root,
            &json!({ "command": "echo airlock-allows-ordinary-commands" }),
            Duration::from_secs(5),
            4096,
        )
        .await
        .expect("an ordinary command must still run");
        assert_eq!(out.exit_code, 0, "{out:?}");
        assert!(
            out.stdout.contains("airlock-allows-ordinary-commands"),
            "{out:?}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
