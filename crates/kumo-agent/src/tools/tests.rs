use super::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use kumo_provider::ChatToolDef;
use serde_json::{json, Value};

use super::filesystem::{read_whole_file_capped, utf8_safe_prefix_len, SimplePattern};
use super::jobs::read_tail;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempWorkspace {
    root: PathBuf,
}

impl TempWorkspace {
    fn new(label: &str) -> Self {
        let unique = format!(
            "kumo_tools_{label}_{}_{}",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        );
        let root = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.root.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, contents).unwrap();
        path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn tool(name: &str) -> ChatToolDef {
    ChatToolDef {
        name: name.to_string(),
        description: format!("{name} description"),
        input_schema: json!({ "type": "object" }),
    }
}

// ---- cap_tool_output ----

#[tokio::test]
async fn with_tool_timeout_passes_results_and_times_out_with_advice() {
    let ok = with_tool_timeout("fs_read", Duration::from_secs(5), async {
        Ok::<_, String>(7)
    })
    .await
    .unwrap();
    assert_eq!(ok, 7);
    let err = with_tool_timeout("fs_read", Duration::from_millis(20), async {
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok::<_, String>(())
    })
    .await
    .unwrap_err();
    assert!(err.contains("fs_read timed out after 20 ms"), "got {err}");
    assert!(err.contains("Narrow the request"), "got {err}");
}
#[test]
fn cap_tool_output_truncates_on_char_boundary_with_marker() {
    let text = "€".repeat(40); // 120 bytes, every char 3 bytes
    let capped = cap_tool_output(text.clone(), 10);
    assert!(capped.starts_with("€€€"), "got {capped:?}");
    assert!(
        !capped.contains('\u{FFFD}'),
        "must not emit replacement chars"
    );
    assert!(
        capped.contains("[truncated: kept 9 of 120 bytes."),
        "got {capped:?}"
    );
    assert!(
        capped.contains("recall_history"),
        "marker must say how to get more"
    );
    let body = capped.split("\n\n[truncated").next().unwrap();
    assert_eq!(body.len(), 9);
    assert_eq!(body, &text[..9]);
}

#[test]
fn cap_tool_output_leaves_short_text_untouched() {
    let text = "hello".to_string();
    assert_eq!(cap_tool_output(text.clone(), 32), text);
    assert_eq!(cap_tool_output(String::new(), 0), "");
}

#[test]
fn cap_tool_output_handles_zero_budget() {
    let capped = cap_tool_output("abc".to_string(), 0);
    assert!(capped.starts_with("[truncated: kept 0 of 3 bytes."));
}

// ---- fs_read ----

fn large_file(workspace: &TempWorkspace) -> String {
    let mut body = String::new();
    for i in 1..=12_000 {
        body.push_str(&format!("row {i} -- 0123456789abcdefghijklmnop\n"));
    }
    assert!(body.len() > 300 * 1024, "fixture must exceed 300 KiB");
    workspace.write("large.txt", &body);
    body
}

#[tokio::test]
async fn fs_read_start_line_beyond_large_file_is_an_explicit_error() {
    let workspace = TempWorkspace::new("fs_read_beyond");
    large_file(&workspace);
    let err = exec_fs_read(
        &workspace.root,
        &json!({ "path": "large.txt", "start_line": 999_999 }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("beyond end of file"), "got {err}");
    assert!(err.contains("12000 lines"), "got {err}");
}

#[tokio::test]
async fn fs_read_range_inside_large_file_returns_requested_lines() {
    let workspace = TempWorkspace::new("fs_read_range");
    large_file(&workspace);
    let out = exec_fs_read(
        &workspace.root,
        &json!({ "path": "large.txt", "start_line": 9_001, "end_line": 9_003 }),
    )
    .await
    .unwrap();
    // Numbered lines are unchanged; fs_read appends its whole-file anchor.
    let (body, anchor) = out.rsplit_once("\n\n").expect("body and anchor");
    assert_eq!(
        body,
        "9001: row 9001 -- 0123456789abcdefghijklmnop\n9002: row 9002 -- 0123456789abcdefghijklmnop\n9003: row 9003 -- 0123456789abcdefghijklmnop"
    );
    assert!(anchor.starts_with("[large.txt#"), "got {anchor}");
}

#[tokio::test]
async fn fs_read_truncation_reports_total_lines_and_next_range() {
    let workspace = TempWorkspace::new("fs_read_trunc");
    large_file(&workspace);
    // Whole-file read that would exceed the budget switches to the numbered
    // form so the model gets line numbers, the total line count, and a range.
    let out = exec_fs_read_capped(&workspace.root, &json!({ "path": "large.txt" }), 512)
        .await
        .unwrap();
    let body_len = out.split("\n\n[truncated").next().unwrap().len();
    assert!(body_len <= 512, "body must respect the budget: {body_len}");
    assert!(out.starts_with("1: row 1"), "got {out}");
    assert!(out.contains("[truncated:"), "got {out}");
    assert!(out.contains("has 12000 lines"), "got {out}");
    assert!(out.contains("Re-run with start_line="), "got {out}");

    let ranged = exec_fs_read_capped(
        &workspace.root,
        &json!({ "path": "large.txt", "start_line": 1 }),
        512,
    )
    .await
    .unwrap();
    assert!(ranged.contains("has 12000 lines"), "got {ranged}");
    assert!(ranged.contains("Re-run with start_line="), "got {ranged}");
    assert!(
        !ranged.contains('\u{FFFD}'),
        "must not emit replacement chars"
    );

    // The tail of the range is reachable and untruncated.
    let tail = exec_fs_read(
        &workspace.root,
        &json!({ "path": "large.txt", "start_line": 11_999, "end_line": 12_000 }),
    )
    .await
    .unwrap();
    let (body, anchor) = tail.rsplit_once("\n\n").expect("body and anchor");
    assert_eq!(
        body,
        "11999: row 11999 -- 0123456789abcdefghijklmnop\n12000: row 12000 -- 0123456789abcdefghijklmnop"
    );
    assert!(anchor.starts_with("[large.txt#"), "got {anchor}");
}

#[tokio::test]
async fn fs_read_clips_single_oversized_line_on_char_boundary() {
    let workspace = TempWorkspace::new("fs_read_longline");
    let body = format!("short\n{}\n", "€".repeat(2000));
    workspace.write("long.txt", &body);
    let out = exec_fs_read_capped(&workspace.root, &json!({ "path": "long.txt" }), 600)
        .await
        .unwrap();
    assert!(out.contains("line 2 is 6000 bytes"), "got {out}");
    assert!(out.contains("[truncated:"), "got {out}");
    assert!(!out.contains('\u{FFFD}'), "must not emit replacement chars");
    let head: String = out.chars().take(40).collect();
    assert!(head.starts_with("1: short\n2: €"), "got {head}");
}

#[test]
fn utf8_safe_prefix_len_trims_only_incomplete_trailing_sequence() {
    // "€" is 3 bytes; cutting after 1 or 2 bytes must back off to the start.
    assert_eq!(utf8_safe_prefix_len(&[0xE2]), 0);
    assert_eq!(utf8_safe_prefix_len(&[0xE2, 0x82]), 0);
    assert_eq!(utf8_safe_prefix_len(&[0xE2, 0x82, 0xAC]), 3);
    assert_eq!(utf8_safe_prefix_len(b"ab\xE2\x82"), 2);
    assert_eq!(utf8_safe_prefix_len(b"abc"), 3);
    assert_eq!(utf8_safe_prefix_len(b""), 0);
    // 4-byte sequence chopped after 3 bytes.
    assert_eq!(utf8_safe_prefix_len("a😀".as_bytes()[..4].as_ref()), 1);
    assert_eq!(utf8_safe_prefix_len("a😀".as_bytes()), 5);
}

#[tokio::test]
async fn fs_read_multibyte_cut_never_emits_replacement_char() {
    let workspace = TempWorkspace::new("fs_read_mb");
    // 4000 x '€' = 12000 bytes with no newlines: forces the byte budget to
    // cut in the middle of a 3-byte character.
    let path = workspace.write("mb.txt", &"€".repeat(4000));

    let (raw, hash) = read_whole_file_capped(&path, 1000, 12_000).await.unwrap();
    assert!(
        hash.is_none(),
        "a budgeted read must not claim a whole-file digest"
    );
    assert!(
        raw.contains("[truncated: kept 999 of 12000 bytes."),
        "got {raw:.80}"
    );
    assert!(!raw.contains('\u{FFFD}'), "must not emit replacement chars");
    let body = raw.split("\n\n[truncated").next().unwrap();
    assert_eq!(body.len(), 999);
    assert!(body.chars().all(|c| c == '€'));

    // The dispatch path for the same file uses the numbered form; it must
    // be just as UTF-8 safe.
    let numbered = exec_fs_read_capped(&workspace.root, &json!({ "path": "mb.txt" }), 1000)
        .await
        .unwrap();
    assert!(numbered.starts_with("1: €"), "got {numbered:.60}");
    assert!(
        !numbered.contains('\u{FFFD}'),
        "must not emit replacement chars"
    );
    assert!(
        numbered.contains("line 1 is 12000 bytes"),
        "got {numbered:.400}"
    );
}

#[tokio::test]
async fn fs_read_renders_invalid_middle_bytes_instead_of_dropping_the_rest() {
    let workspace = TempWorkspace::new("fs_read_invalid");
    let path = workspace.root.join("bin.txt");
    std::fs::write(&path, b"head\xFF\xFEtail\nsecond\n").unwrap();
    let out = exec_fs_read(&workspace.root, &json!({ "path": "bin.txt" }))
        .await
        .unwrap();
    assert!(
        out.contains("second"),
        "text after invalid bytes must survive: {out:?}"
    );
    assert!(out.contains("tail"), "got {out:?}");
}

#[tokio::test]
async fn fs_read_range_on_oversized_file_points_at_shell_exec() {
    let workspace = TempWorkspace::new("fs_read_huge");
    let path = workspace.root.join("huge.txt");
    // Sparse-ish 20 MiB file: past the line-scan limit.
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(20 * 1024 * 1024).unwrap();
    drop(file);
    let err = exec_fs_read(
        &workspace.root,
        &json!({ "path": "huge.txt", "start_line": 5 }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("line-scan limit"), "got {err}");
    assert!(err.contains("shell_exec"), "got {err}");
    // The unbounded form still reads the head instead of failing.
    let head = exec_fs_read_capped(&workspace.root, &json!({ "path": "huge.txt" }), 64)
        .await
        .unwrap();
    assert!(head.contains("[truncated: kept"), "got {head:?}");
}

#[tokio::test]
async fn fs_read_rejects_bad_ranges() {
    let workspace = TempWorkspace::new("fs_read_bad");
    workspace.write("small.txt", "a\nb\n");
    let err = exec_fs_read(
        &workspace.root,
        &json!({ "path": "small.txt", "start_line": 3, "end_line": 1 }),
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("end_line (1) must be >= start_line (3)"),
        "got {err}"
    );
    let err = exec_fs_read(
        &workspace.root,
        &json!({ "path": "small.txt", "start_line": 0 }),
    )
    .await
    .unwrap_err();
    assert!(err.contains("must be >= 1"), "got {err}");
}

// ---- fs_glob / fs_grep ----

#[test]
fn fs_glob_finds_matching_files_and_skips_noise_dirs() {
    let workspace = TempWorkspace::new("fs_glob");
    workspace.write("src/main.rs", "fn main() {}");
    workspace.write("src/nested/deep.rs", "// deep");
    workspace.write("src/notes.txt", "hello");
    workspace.write("target/debug/junk.rs", "// build output");
    workspace.write(".git/config.rs", "// not source");

    let out = exec_fs_glob(&workspace.root, &json!({ "pattern": "**/*.rs" })).unwrap();
    assert!(out.contains("src/main.rs"), "got {out}");
    assert!(out.contains("src/nested/deep.rs"), "got {out}");
    assert!(
        !out.contains("notes.txt"),
        "non-matching file leaked: {out}"
    );
    assert!(!out.contains("target/"), "target must be skipped: {out}");
    assert!(!out.contains(".git/"), ".git must be skipped: {out}");
}

#[test]
fn fs_glob_reports_no_match_and_respects_limit() {
    let workspace = TempWorkspace::new("fs_glob_limit");
    for i in 0..5 {
        workspace.write(&format!("f{i}.txt"), "x");
    }
    let none = exec_fs_glob(&workspace.root, &json!({ "pattern": "**/*.rs" })).unwrap();
    assert!(none.contains("no files match"), "got {none}");

    let limited =
        exec_fs_glob(&workspace.root, &json!({ "pattern": "*.txt", "limit": 2 })).unwrap();
    assert!(limited.contains("truncated at 2"), "got {limited}");
}

#[test]
fn fs_glob_rejects_an_escaping_path() {
    let workspace = TempWorkspace::new("fs_glob_escape");
    let err =
        exec_fs_glob(&workspace.root, &json!({ "pattern": "*", "path": "../.." })).unwrap_err();
    assert!(err.contains("escapes workspace"), "got {err}");
}

#[test]
fn fs_grep_returns_path_and_line_matches() {
    let workspace = TempWorkspace::new("fs_grep");
    workspace.write("src/a.rs", "fn alpha() {}\nfn beta() {}\n");
    workspace.write("src/b.txt", "alpha in text\n");
    workspace.write("target/c.rs", "// alpha build artifact");

    let out = exec_fs_grep(&workspace.root, &json!({ "pattern": "alpha" })).unwrap();
    assert!(out.contains("src/a.rs:1:"), "got {out}");
    assert!(out.contains("src/b.txt:1:"), "got {out}");
    assert!(!out.contains("target/"), "target must be skipped: {out}");
}

#[test]
fn fs_grep_honours_include_ignore_case_and_limit() {
    let workspace = TempWorkspace::new("fs_grep_opts");
    workspace.write("src/a.rs", "Hello\nhello\nHELLO\n");
    workspace.write("src/a.txt", "hello\n");

    let rs_only = exec_fs_grep(
        &workspace.root,
        &json!({ "pattern": "hello", "include": "*.rs", "ignore_case": true }),
    )
    .unwrap();
    assert!(rs_only.contains("src/a.rs:1:"), "got {rs_only}");
    assert!(
        !rs_only.contains("a.txt"),
        "include filter failed: {rs_only}"
    );

    let limited = exec_fs_grep(
        &workspace.root,
        &json!({ "pattern": "hello", "ignore_case": true, "limit": 1 }),
    )
    .unwrap();
    assert!(limited.contains("truncated at 1"), "got {limited}");
}

#[test]
fn fs_grep_rejects_an_invalid_pattern() {
    let workspace = TempWorkspace::new("fs_grep_bad");
    let err = exec_fs_grep(&workspace.root, &json!({ "pattern": "[unclosed" })).unwrap_err();
    assert!(err.contains("invalid pattern"), "got {err}");
}

#[test]
fn fs_grep_skips_binary_files() {
    let workspace = TempWorkspace::new("fs_grep_binary");
    let path = workspace.root.join("blob.bin");
    std::fs::write(&path, [0u8, 1, 2, b'n', b'e', b'e', b'd', b'l', b'e']).unwrap();
    workspace.write("src/a.rs", "needle here");

    let out = exec_fs_grep(&workspace.root, &json!({ "pattern": "needle" })).unwrap();
    assert!(out.contains("src/a.rs:1:"), "got {out}");
    assert!(!out.contains("blob.bin"), "binary file leaked: {out}");
}

// ---- background jobs ----

#[test]
fn read_tail_returns_the_end_of_a_file_on_a_char_boundary() {
    let workspace = TempWorkspace::new("job_tail");
    let path = workspace.write("out.log", "héllo wörld à la fin");
    let (tail, total) = read_tail(&path, 8);
    assert_eq!(total as usize, path.metadata().unwrap().len() as usize);
    assert!(tail.len() <= 8, "got {tail:?}");
    assert!(
        !tail.starts_with('\u{fffd}'),
        "tail must not start mid-character: {tail:?}"
    );
}

#[test]
fn read_tail_of_a_missing_file_is_empty() {
    let workspace = TempWorkspace::new("job_tail_missing");
    let (tail, total) = read_tail(&workspace.root.join("nope.log"), 64);
    assert!(tail.is_empty());
    assert_eq!(total, 0);
}

#[test]
fn job_paths_live_under_the_workspace() {
    let root = Path::new("/workspace");
    let (log, sentinel) = job_paths(root, "sh-abc123");
    assert!(log.starts_with("/workspace/artifacts/jobs"));
    assert_eq!(sentinel.extension().and_then(|e| e.to_str()), Some("exit"));
    assert!(log.to_string_lossy().contains("sh-abc123"));
}

#[test]
fn probe_reports_exited_from_the_sentinel_even_without_a_pid() {
    let workspace = TempWorkspace::new("job_probe");
    let log = workspace.write("job.log", "build output");
    let sentinel = workspace.write("job.exit", "0\n");

    let probe = probe_shell_job(&log, &sentinel, None, None, 1024);
    assert_eq!(probe.status, JobProbeStatus::Exited(0));
    assert!(probe.tail.contains("build output"));
    assert!(probe.output_bytes > 0);
}

#[test]
fn probe_reports_a_nonzero_exit_code() {
    let workspace = TempWorkspace::new("job_probe_fail");
    let log = workspace.write("job.log", "error: nope");
    let sentinel = workspace.write("job.exit", "101");

    let probe = probe_shell_job(&log, &sentinel, None, None, 1024);
    assert_eq!(probe.status, JobProbeStatus::Exited(101));
}

#[test]
fn probe_reports_lost_when_there_is_no_sentinel_and_no_live_process() {
    let workspace = TempWorkspace::new("job_probe_lost");
    let log = workspace.write("job.log", "partial");

    // A pid that cannot be running: start time will not match, or /proc has no entry.
    let probe = probe_shell_job(
        &log,
        &workspace.root.join("job.exit"),
        Some(999_999),
        Some(1),
        1024,
    );
    assert_eq!(probe.status, JobProbeStatus::Lost);
    assert!(probe.tail.contains("partial"));
}

#[test]
fn probe_reports_running_for_our_own_process() {
    let workspace = TempWorkspace::new("job_probe_running");
    let log = workspace.write("job.log", "working");
    let pid = std::process::id() as i64;
    let starttime = proc_starttime(pid);

    let probe = probe_shell_job(
        &log,
        &workspace.root.join("job.exit"),
        Some(pid),
        starttime,
        1024,
    );
    assert_eq!(
        probe.status,
        JobProbeStatus::Running,
        "the test process itself is alive and its starttime matches"
    );
}

#[test]
fn pid_is_live_rejects_a_mismatched_starttime() {
    let pid = std::process::id() as i64;
    assert!(pid_is_live(pid, proc_starttime(pid)));
    // A wrong starttime means the pid was recycled: not the same process.
    assert!(!pid_is_live(pid, Some(1)));
}

#[tokio::test]
async fn spawn_background_records_the_exit_code_in_the_sentinel() {
    let workspace = TempWorkspace::new("job_spawn");
    let job_id = new_job_id();
    let (log, sentinel) = job_paths(&workspace.root, &job_id);

    let spawned = spawn_background_shell(
        &workspace.root,
        &json!({ "command": "echo hello-from-job; exit 3" }),
        &job_id,
        &log,
        &sentinel,
    )
    .await
    .unwrap();
    assert!(spawned.pid.is_some());

    // Wait for the sentinel: the shell writes it whatever the command does.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut observed = None;
    while Instant::now() < deadline {
        let probe = probe_shell_job(&log, &sentinel, spawned.pid.map(|p| p as i64), None, 4096);
        if let JobProbeStatus::Exited(code) = probe.status {
            observed = Some((code, probe.tail));
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (code, tail) = observed.expect("job should have written its exit sentinel");
    assert_eq!(
        code, 3,
        "the command's own exit code must survive the wrapper"
    );
    assert!(tail.contains("hello-from-job"), "got {tail:?}");
}

#[tokio::test]
async fn spawn_background_writes_output_to_the_log_file_not_a_pipe() {
    let workspace = TempWorkspace::new("job_spawn_log");
    let job_id = new_job_id();
    let (log, sentinel) = job_paths(&workspace.root, &job_id);

    spawn_background_shell(
        &workspace.root,
        &json!({ "command": "printf 'line-a\\nline-b\\n'" }),
        &job_id,
        &log,
        &sentinel,
    )
    .await
    .unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if sentinel.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let content = std::fs::read_to_string(&log).unwrap();
    assert!(content.contains("line-a"), "got {content:?}");
    assert!(content.contains("line-b"), "got {content:?}");
}

#[test]
fn simple_pattern_handles_star_star_and_question_mark() {
    let deep = SimplePattern::new("**/*.rs").unwrap();
    assert!(deep.matches("src/main.rs"));
    assert!(deep.matches("src/a/b/c.rs"));
    assert!(!deep.matches("src/main.ts"));

    let flat = SimplePattern::new("src/*.rs").unwrap();
    assert!(flat.matches("src/main.rs"));
    assert!(
        !flat.matches("src/a/main.rs"),
        "* must not cross directories"
    );

    let single = SimplePattern::new("src/?.rs").unwrap();
    assert!(single.matches("src/a.rs"));
    assert!(!single.matches("src/ab.rs"));
}

// ---- fs_edit ----

#[test]
fn fs_edit_replaces_unique_match() {
    let workspace = TempWorkspace::new("fs_edit_unique");
    workspace.write("app.txt", "alpha\nbeta\ngamma\n");
    let out = exec_fs_edit(
        &workspace.root,
        &json!({ "path": "app.txt", "old_string": "beta", "new_string": "BETA" }),
    )
    .unwrap();
    assert!(out.contains("replaced 1 occurrence at line 2"), "got {out}");
    let contents = std::fs::read_to_string(workspace.root.join("app.txt")).unwrap();
    assert_eq!(contents, "alpha\nBETA\ngamma\n");
    assert!(!out.contains("BETA"), "summary must not echo the file");
}

#[test]
fn fs_edit_zero_matches_reports_count_and_context() {
    let workspace = TempWorkspace::new("fs_edit_zero");
    workspace.write("app.txt", "alpha\nbeta\ngamma\n");
    let err = exec_fs_edit(
        &workspace.root,
        &json!({ "path": "app.txt", "old_string": "betaX", "new_string": "x" }),
    )
    .unwrap_err();
    assert!(err.contains("0 occurrences"), "got {err}");
    assert!(err.contains("Closest line is 2"), "got {err}");
    assert!(err.contains("beta"), "got {err}");
}

#[test]
fn fs_edit_multiple_matches_require_replace_all() {
    let workspace = TempWorkspace::new("fs_edit_multi");
    workspace.write("app.txt", "x\nx\nx\n");
    let err = exec_fs_edit(
        &workspace.root,
        &json!({ "path": "app.txt", "old_string": "x", "new_string": "y" }),
    )
    .unwrap_err();
    assert!(err.contains("occurs 3 times"), "got {err}");
    assert!(err.contains("replace_all=true"), "got {err}");

    let out = exec_fs_edit(
        &workspace.root,
        &json!({ "path": "app.txt", "old_string": "x", "new_string": "y", "replace_all": true }),
    )
    .unwrap();
    assert!(out.contains("replaced 3 occurrences"), "got {out}");
    assert_eq!(
        std::fs::read_to_string(workspace.root.join("app.txt")).unwrap(),
        "y\ny\ny\n"
    );
}

#[test]
fn fs_edit_rejects_identical_strings_and_empty_old_string() {
    let workspace = TempWorkspace::new("fs_edit_identical");
    workspace.write("app.txt", "hello\n");
    let err = exec_fs_edit(
        &workspace.root,
        &json!({ "path": "app.txt", "old_string": "hello", "new_string": "hello" }),
    )
    .unwrap_err();
    assert!(err.contains("identical"), "got {err}");
    let err = exec_fs_edit(
        &workspace.root,
        &json!({ "path": "app.txt", "old_string": "", "new_string": "x" }),
    )
    .unwrap_err();
    assert!(err.contains("must not be empty"), "got {err}");
}

#[test]
fn fs_edit_tool_def_is_exported_and_valid() {
    let def = fs_edit_tool_def();
    assert_eq!(def.name, "fs_edit");
    assert_eq!(def.input_schema["additionalProperties"], false);
    assert_eq!(
        def.input_schema["required"],
        json!(["path", "old_string", "new_string"])
    );
    // The shipped definition must accept the documented happy path.
    validate_tool_args(
        &def.input_schema,
        &json!({ "path": "a.txt", "old_string": "a", "new_string": "b" }),
    )
    .unwrap();
}

#[test]
fn switch_model_tool_def_lists_every_rail_id() {
    // Drift lock: whenever a rail is added to ALL_RAIL_TARGETS, the
    // switch_model description the model reads must name it too.
    let def = super::defs::switch_model_tool_def();
    assert_eq!(def.name, "switch_model");
    for target in crate::reroute::ALL_RAIL_TARGETS {
        assert!(
            def.description.contains(target.rail_id),
            "switch_model description is missing rail_id {}",
            target.rail_id
        );
    }
}

// ---- shell_exec ----

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_capped_honours_byte_cap_without_deadlock() {
    let workspace = TempWorkspace::new("shell_cap");
    let start = Instant::now();
    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "head -c 3000000 /dev/zero" }),
        Duration::from_secs(20),
        4096,
    )
    .await
    .unwrap();
    assert!(!out.timed_out, "command should finish: {out:?}");
    assert_eq!(out.exit_code, 0);
    assert!(out.truncated, "3 MB through a 4 KiB cap must truncate");
    assert!(
        out.stdout.starts_with("[truncated") || out.stdout.starts_with('\u{0}'),
        "{:?}",
        out.stdout
    );
    assert!(out.stdout.len() >= 4096);
    assert!(out.stdout.len() <= 4096 + 512, "len {}", out.stdout.len());
    assert!(
        out.stdout
            .contains("[truncated: stdout capped at 4096 bytes"),
        "{:?}",
        out.stdout
    );
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_capped_timeout_kills_process_group_quickly() {
    let workspace = TempWorkspace::new("shell_timeout");
    let start = Instant::now();
    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "sleep 30" }),
        Duration::from_secs(1),
        4096,
    )
    .await
    .unwrap();
    let elapsed = start.elapsed();
    assert!(out.timed_out, "must report timeout: {out:?}");
    assert_eq!(out.exit_code, -1);
    assert!(!out.truncated);
    assert!(
        elapsed < Duration::from_secs(10),
        "timeout must not wait for the child (elapsed {elapsed:?})"
    );
    assert!(out.stderr.contains("timed out"), "{:?}", out.stderr);
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_capped_keeps_partial_output_before_timeout() {
    let workspace = TempWorkspace::new("shell_partial");
    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "printf 'line-before-timeout\\n'; sleep 30" }),
        Duration::from_secs(1),
        4096,
    )
    .await
    .unwrap();
    assert!(out.timed_out, "{out:?}");
    assert_eq!(
        out.stdout, "line-before-timeout\n",
        "partial output must survive"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_capped_timeout_kills_grandchildren() {
    let workspace = TempWorkspace::new("shell_grandchild");
    // The backgrounded `sleep` is a grandchild of our spawned `sh`.
    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "sleep 300 & echo $! > grandchild.pid; wait" }),
        Duration::from_secs(1),
        4096,
    )
    .await
    .unwrap();
    assert!(out.timed_out, "{out:?}");
    let pid_text = std::fs::read_to_string(workspace.root.join("grandchild.pid")).unwrap();
    let pid = pid_text.trim().to_string();
    assert!(!pid.is_empty(), "pid file must be written");
    // Give the group kill a moment to land, then confirm the pid is gone.
    let mut alive = true;
    for _ in 0..20 {
        let status = std::process::Command::new("/bin/kill")
            .args(["-0", "--", pid.as_str()])
            .stderr(std::process::Stdio::null())
            .status()
            .expect("kill -0 must run");
        alive = status.success();
        if !alive {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        !alive,
        "grandchild pid {pid} survived the process-group kill"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_capped_captures_stderr_and_exit_code() {
    let workspace = TempWorkspace::new("shell_stderr");
    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "echo oops >&2; exit 7" }),
        Duration::from_secs(10),
        4096,
    )
    .await
    .unwrap();
    assert_eq!(out.exit_code, 7);
    assert_eq!(out.stderr, "oops\n");
    assert!(!out.timed_out);
    assert!(!out.truncated);
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_capped_ignores_stdin() {
    let workspace = TempWorkspace::new("shell_stdin");
    // `cat` must see EOF immediately instead of hanging on our stdin.
    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "cat; echo done" }),
        Duration::from_secs(5),
        4096,
    )
    .await
    .unwrap();
    assert!(!out.timed_out, "{out:?}");
    assert_eq!(out.stdout, "done\n");
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_capped_scrubs_secret_environment() {
    std::env::set_var("KUMO_MASTER_KEY", "top-secret-value");
    std::env::set_var("MY_SECRET_TOKEN", "another-secret");
    let workspace = TempWorkspace::new("shell_env");
    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "printf '%s|%s' \"$KUMO_MASTER_KEY\" \"$MY_SECRET_TOKEN\"" }),
        Duration::from_secs(10),
        4096,
    )
    .await
    .unwrap();
    assert_eq!(out.exit_code, 0, "{out:?}");
    assert_eq!(out.stdout, "|", "secrets leaked into the child env");

    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "printenv PATH" }),
        Duration::from_secs(10),
        4096,
    )
    .await
    .unwrap();
    assert!(!out.stdout.trim().is_empty(), "PATH must survive scrubbing");
}

#[test]
fn sensitive_env_names_are_classified() {
    assert!(is_sensitive_env_name("KUMO_MASTER_KEY"));
    assert!(is_sensitive_env_name("OPENAI_API_KEY"));
    assert!(is_sensitive_env_name("GITHUB_TOKEN"));
    assert!(is_sensitive_env_name("db_password"));
    assert!(!is_sensitive_env_name("PATH"));
    assert!(!is_sensitive_env_name("HOME"));
    assert!(!is_sensitive_env_name("TMPDIR"));
}

/// The applied deadline must be echoed back. Without it a request above the ceiling is
/// silently clamped and the model reasons about a timeout value that never applied.
#[test]
fn shell_result_echoes_the_applied_deadline() {
    let output = ShellOutput {
        exit_code: 0,
        stdout: "ok".into(),
        stderr: String::new(),
        truncated: false,
        timed_out: false,
        duration_ms: 12,
    };
    let json: Value = serde_json::from_str(&shell_output_to_json(
        &output,
        Some(Duration::from_secs(600)),
    ))
    .unwrap();
    assert_eq!(json["timeout_applied_seconds"], 600);
    assert_eq!(json["next"], "Finished within its deadline.");

    // Omitted when the caller did not supply a deadline (e.g. the legacy wrapper path).
    let no_deadline: Value = serde_json::from_str(&shell_output_to_json(&output, None)).unwrap();
    assert!(no_deadline.get("timeout_applied_seconds").is_none());
}

/// A timeout must not read as a broken command — the next action differs sharply.
#[test]
fn timed_out_result_steers_the_next_action() {
    let output = ShellOutput {
        exit_code: -1,
        stdout: "partial".into(),
        stderr: String::new(),
        truncated: false,
        timed_out: true,
        duration_ms: 30_000,
    };
    let json: Value = serde_json::from_str(&shell_output_to_json(
        &output,
        Some(Duration::from_secs(30)),
    ))
    .unwrap();
    assert_eq!(json["success"], false);
    let next = json["next"].as_str().unwrap();
    assert!(
        next.contains("deadline"),
        "must frame the timeout as a chosen deadline, got: {next}"
    );
    assert!(
        next.contains("background"),
        "must point at the escape hatch, got: {next}"
    );
    assert!(
        next.contains("partial file") || next.contains("held lock"),
        "must warn about side effects of a kill, got: {next}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_wrapper_returns_structured_json() {
    let workspace = TempWorkspace::new("shell_json");
    let out = exec_shell_exec(&workspace.root, &json!({ "command": "echo hi" }))
        .await
        .unwrap();
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["exit_code"], 0);
    assert_eq!(parsed["stdout"], "hi\n");
    assert_eq!(parsed["truncated"], false);
    assert_eq!(parsed["timed_out"], false);
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_wrapper_respects_global_output_budget() {
    let workspace = TempWorkspace::new("shell_json_budget");
    // ~1 MB of output through the backwards-compatible wrapper.
    let out = exec_shell_exec(
        &workspace.root,
        &json!({ "command": "head -c 1000000 /dev/zero | tr '\\0' 'x'" }),
    )
    .await
    .unwrap();
    assert!(
        out.len() <= DEFAULT_TOOL_OUTPUT_MAX_BYTES,
        "wrapper leaked {} bytes past the {DEFAULT_TOOL_OUTPUT_MAX_BYTES}-byte budget",
        out.len()
    );
    assert!(out.contains("[truncated:"), "must say output was lost");
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["truncated"], true);
    assert_eq!(parsed["exit_code"], 0);
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_wrapper_json_stays_parseable_with_binary_output() {
    let workspace = TempWorkspace::new("shell_json_nul");
    // NULs expand 6x under JSON escaping, which is the worst case for the
    // "shrink then serialize" path.
    let out = exec_shell_exec(
        &workspace.root,
        &json!({ "command": "head -c 200000 /dev/zero" }),
    )
    .await
    .unwrap();
    assert!(
        out.len() <= DEFAULT_TOOL_OUTPUT_MAX_BYTES,
        "leaked {} bytes",
        out.len()
    );
    let parsed: Value = serde_json::from_str(&out).expect("result must stay valid JSON");
    assert_eq!(parsed["truncated"], true);
}

#[cfg(unix)]
#[tokio::test]
async fn shell_exec_capped_survives_yes_style_unbounded_output() {
    let workspace = TempWorkspace::new("shell_yes");
    // `yes` never exits on its own; the timeout must stop it and the cap
    // must keep memory bounded even while it streams.
    let out = exec_shell_exec_capped(
        &workspace.root,
        &json!({ "command": "yes kumo" }),
        Duration::from_secs(1),
        8192,
    )
    .await
    .unwrap();
    assert!(out.timed_out, "{out:?}");
    assert!(out.truncated, "stdout must report truncation");
    assert_eq!(
        out.stdout.len(),
        8192 + stream_truncation_marker("stdout", 8192).len()
    );
}

// ---- validate_tool_args ----

#[test]
fn validate_tool_args_rejects_missing_required() {
    let schema = builtin_tool_schema("fs_read").unwrap();
    let err = validate_tool_args_for("fs_read", &schema, &json!({ "start_line": 2 })).unwrap_err();
    assert!(err.contains("missing required field 'path'"), "got {err}");
    assert!(
        err.starts_with("invalid arguments for fs_read:"),
        "got {err}"
    );
}

#[test]
fn validate_tool_args_rejects_wrong_type() {
    let schema = builtin_tool_schema("fs_read").unwrap();
    let err = validate_tool_args_for("fs_read", &schema, &json!({ "path": 5 })).unwrap_err();
    assert!(
        err.contains("'path' must be of type string (got 5)"),
        "got {err}"
    );
}

#[test]
fn validate_tool_args_rejects_enum_violation() {
    let schema = builtin_tool_schema("create_luau_plugin").unwrap();
    let err = validate_tool_args_for(
        "create_luau_plugin",
        &schema,
        &json!({ "plugin_id": "p", "script": "return 1", "kv": "sometimes" }),
    )
    .unwrap_err();
    assert!(err.contains("'kv' must be one of"), "got {err}");
    assert!(err.contains("sometimes"), "got {err}");
}

#[test]
fn validate_tool_args_rejects_minimum_and_maximum_violations() {
    let schema = builtin_tool_schema("fs_read").unwrap();
    let err = validate_tool_args_for(
        "fs_read",
        &schema,
        &json!({ "path": "a.txt", "start_line": 0 }),
    )
    .unwrap_err();
    assert!(
        err.contains("'start_line' must be >= 1 (got 0)"),
        "got {err}"
    );

    let schema = builtin_tool_schema("recall_history").unwrap();
    let err = validate_tool_args_for(
        "recall_history",
        &schema,
        &json!({ "query": "q", "limit": 99 }),
    )
    .unwrap_err();
    assert!(err.contains("'limit' must be <= 50 (got 99)"), "got {err}");
}

#[test]
fn validate_tool_args_rejects_unknown_keys_when_closed() {
    let schema = json!({
        "type": "object",
        "properties": { "a": { "type": "string" } },
        "additionalProperties": false
    });
    let err = validate_tool_args(&schema, &json!({ "a": "x", "b": 1 })).unwrap_err();
    assert!(err.contains("unexpected field 'b'"), "got {err}");
}

#[test]
fn validate_tool_args_accepts_valid_payload_and_ignores_unknown_keywords() {
    let schema = builtin_tool_schema("fs_read").unwrap();
    validate_tool_args(
        &schema,
        &json!({ "path": "a.txt", "start_line": 2, "end_line": 4 }),
    )
    .unwrap();

    let schema = json!({
        "$comment": "unknown keywords must be ignored",
        "type": "object",
        "x-internal": { "whatever": true },
        "properties": {
            "name": { "type": "string", "title": "ignored", "format": "hostname" }
        },
        "required": ["name"]
    });
    validate_tool_args(&schema, &json!({ "name": "kumo" })).unwrap();
}

#[test]
fn builtin_defs_and_schemas_are_self_consistent() {
    let defs = builtin_tool_defs();
    let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "fs_read",
            "fs_write",
            "shell_exec",
            "shell_job",
            "recall_history",
            "create_luau_plugin",
            "fs_glob",
            "fs_grep",
            "switch_model"
        ],
        "builtin list changed; update the dispatcher alongside it"
    );
    for def in &defs {
        assert!(is_valid_tool_name(&def.name), "bad name {}", def.name);
        // Every builtin schema must be retrievable by name and identical.
        let by_name = builtin_tool_schema(&def.name).expect("schema lookup by name");
        assert_eq!(
            by_name, def.input_schema,
            "schema mismatch for {}",
            def.name
        );
        assert_eq!(def.input_schema["type"], "object", "{}", def.name);

        // An empty payload must be rejected whenever the schema requires fields.
        if let Some(required) = def.input_schema["required"].as_array() {
            if !required.is_empty() {
                let err =
                    validate_tool_args_for(&def.name, &def.input_schema, &json!({})).unwrap_err();
                assert!(
                    err.contains("missing required field"),
                    "{}: {err}",
                    def.name
                );
            }
        }
    }

    // `fs_edit` ships as an opt-in definition so a host that has not wired the
    // dispatcher arm can omit it.
    assert!(
        !names.contains(&"fs_edit"),
        "fs_edit is opt-in via fs_edit_tool_def()"
    );
    let fs_edit_schema = builtin_tool_schema("fs_edit").expect("fs_edit schema must resolve");
    assert_eq!(fs_edit_schema, fs_edit_tool_def().input_schema);

    let with_edit: Vec<String> = builtin_tool_defs_including_fs_edit()
        .into_iter()
        .map(|def| def.name)
        .collect();
    assert!(with_edit.contains(&"fs_edit".to_string()), "{with_edit:?}");
    assert_eq!(with_edit.len(), names.len() + 1);

    assert!(builtin_tool_schema("nope").is_none());
}

#[test]
fn validate_tool_args_treats_null_optional_fields_as_absent() {
    let schema = builtin_tool_schema("fs_read").unwrap();
    validate_tool_args(&schema, &json!({ "path": "a.txt", "start_line": null })).unwrap();
    // A required field must still be present; null is not a substitute.
    let err = validate_tool_args(&schema, &json!({ "path": null })).unwrap_err();
    assert!(err.contains("'path' must be of type string"), "got {err}");
}

#[test]
fn validate_tool_args_accepts_representative_valid_payloads() {
    let cases = [
        ("fs_read", json!({ "path": "a.txt", "start_line": 1 })),
        ("fs_write", json!({ "path": "a.txt", "content": "x" })),
        (
            "fs_edit",
            json!({ "path": "a.txt", "old_string": "a", "new_string": "b", "replace_all": false }),
        ),
        ("shell_exec", json!({ "command": "ls" })),
        ("recall_history", json!({ "query": "q", "limit": 5 })),
        (
            "create_luau_plugin",
            json!({
                "plugin_id": "p",
                "script": "return 1",
                "hooks": ["on_message"],
                "kv": "read",
                "ui": true
            }),
        ),
    ];
    for (name, payload) in cases {
        let schema = builtin_tool_schema(name).unwrap();
        validate_tool_args_for(name, &schema, &payload)
            .unwrap_or_else(|e| panic!("{name} rejected a valid payload: {e}"));
    }

    // Nested array item types are enforced too.
    let schema = builtin_tool_schema("create_luau_plugin").unwrap();
    let err = validate_tool_args_for(
        "create_luau_plugin",
        &schema,
        &json!({ "plugin_id": "p", "script": "s", "hooks": ["ok", 3] }),
    )
    .unwrap_err();
    assert!(
        err.contains("'hooks[1]' must be of type string"),
        "got {err}"
    );
}

// ---- ToolRegistry ----

#[test]
fn tool_registry_builtin_beats_plugin() {
    let mut registry = ToolRegistry::new();
    registry
        .insert(tool("fs_read"), ToolSource::Builtin)
        .unwrap();
    registry
        .insert(
            ChatToolDef {
                name: "fs_read".into(),
                description: "plugin impostor".into(),
                input_schema: json!({}),
            },
            ToolSource::Plugin("impostor".into()),
        )
        .unwrap();
    let defs = registry.into_sorted_vec();
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].description, "fs_read description");
}

#[test]
fn tool_registry_two_plugins_colliding_returns_error() {
    let mut registry = ToolRegistry::new();
    registry
        .insert(tool("deploy"), ToolSource::Plugin("alpha".into()))
        .unwrap();
    let err = registry
        .insert(tool("deploy"), ToolSource::Plugin("beta".into()))
        .unwrap_err();
    assert!(
        err.contains("tool name collision for 'deploy'"),
        "got {err}"
    );
    assert!(err.contains("plugin 'alpha'"), "got {err}");
    assert!(err.contains("plugin 'beta'"), "got {err}");
    assert_eq!(registry.len(), 1);
    assert_eq!(
        registry.get("deploy").unwrap().description,
        "deploy description"
    );
}

#[test]
fn tool_registry_sorted_and_stable_across_builds() {
    let build = || {
        let mut registry = ToolRegistry::new();
        registry
            .insert(tool("zeta"), ToolSource::Mcp("srv".into()))
            .unwrap();
        registry.insert(tool("alpha"), ToolSource::Builtin).unwrap();
        registry
            .insert(tool("mike"), ToolSource::Management)
            .unwrap();
        registry
            .into_sorted_vec()
            .into_iter()
            .map(|def| def.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(build(), vec!["alpha", "mike", "zeta"]);
    assert_eq!(build(), build());
}

#[test]
fn tool_registry_precedence_chain_and_shadowing() {
    let mut registry = ToolRegistry::new();
    registry
        .insert(tool("t"), ToolSource::Mcp("srv".into()))
        .unwrap();
    assert_eq!(registry.get("t").unwrap().description, "t description");
    registry
        .insert(
            ChatToolDef {
                name: "t".into(),
                description: "plugin".into(),
                input_schema: json!({}),
            },
            ToolSource::Plugin("p".into()),
        )
        .unwrap();
    assert_eq!(registry.get("t").unwrap().description, "plugin");
    registry
        .insert(
            ChatToolDef {
                name: "t".into(),
                description: "management".into(),
                input_schema: json!({}),
            },
            ToolSource::Management,
        )
        .unwrap();
    assert_eq!(registry.get("t").unwrap().description, "management");
    registry
        .insert(
            ChatToolDef {
                name: "t".into(),
                description: "builtin".into(),
                input_schema: json!({}),
            },
            ToolSource::Builtin,
        )
        .unwrap();
    // A late, lower-precedence claim must not displace the builtin.
    registry
        .insert(tool("t"), ToolSource::Mcp("other".into()))
        .unwrap();
    let defs = registry.into_sorted_vec();
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].description, "builtin");
}

#[test]
fn tool_registry_same_source_duplicate_keeps_first_without_error() {
    let mut registry = ToolRegistry::new();
    registry
        .insert(
            ChatToolDef {
                name: "dup".into(),
                description: "first".into(),
                input_schema: json!({}),
            },
            ToolSource::Plugin("one".into()),
        )
        .unwrap();
    // Not two *different* sources, so this is a warning, not a hard error.
    registry
        .insert(
            ChatToolDef {
                name: "dup".into(),
                description: "second".into(),
                input_schema: json!({}),
            },
            ToolSource::Plugin("one".into()),
        )
        .unwrap();
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.get("dup").unwrap().description, "first");
    // Identical re-registration is a no-op.
    let same = registry.get("dup").unwrap().clone();
    registry
        .insert(same, ToolSource::Plugin("one".into()))
        .unwrap();
    assert_eq!(registry.len(), 1);
}

#[test]
fn tool_registry_rejects_invalid_names() {
    let mut registry = ToolRegistry::new();
    assert!(registry
        .insert(tool("bad name"), ToolSource::Builtin)
        .is_err());
    assert!(registry.insert(tool("bad!"), ToolSource::Builtin).is_err());
    assert!(registry.insert(tool(""), ToolSource::Builtin).is_err());
    let long = "a".repeat(65);
    assert!(registry.insert(tool(&long), ToolSource::Builtin).is_err());
    assert!(registry
        .insert(tool(&"a".repeat(64)), ToolSource::Builtin)
        .is_ok());
    assert!(is_valid_tool_name("fs_read-2"));
    assert!(!is_valid_tool_name("fs.read"));
}
