//! Diff-scoped guard against edits that quietly weaken a test suite.
//!
//! This repository already ships ignored and `should_panic` tests, so scanning a
//! whole file (or the whole repository) would raise false positives. The gate
//! therefore inspects only the lines a single edit adds or removes:
//!
//! * added `#[ignore]` disables a test that used to run;
//! * removing `#[should_panic]` drops the panic expectation;
//! * deleting assertion lines removes coverage;
//! * newly added `todo!()` / `unimplemented!()` / `unreachable!()` leave code
//!   stubbed out.
//!
//! Removing `#[ignore]` is a *strengthening* move and stays allowed.

use super::core::cap_tool_output;

/// How many offending lines of one kind are quoted in the rejection message.
const MAX_QUOTED_LINES: usize = 3;
/// Byte budget for a quoted source line, so one long line cannot flood the message.
const SNIPPET_MAX_BYTES: usize = 160;

/// Content markers that make a file count as test code even when the path is not
/// under a `tests/` directory (inline `#[cfg(test)] mod tests` is the common case).
const TEST_MARKERS: &[&str] = &["#[test]", "#[tokio::test]", "#[cfg(test)]", "mod tests"];
/// Macros that express an assertion.
const ASSERT_MARKERS: &[&str] = &[
    "assert!",
    "assert_eq!",
    "assert_ne!",
    "debug_assert!",
    "assert_matches!",
];
/// Stub macros that leave behaviour unimplemented.
const STUB_MARKERS: &[&str] = &["todo!(", "unimplemented!(", "unreachable!("];
const IGNORE_ATTR: &str = "#[ignore";
const SHOULD_PANIC_ATTR: &str = "#[should_panic";

/// A line the edit introduced, numbered in the new content.
struct AddedLine<'a> {
    line_no: usize,
    text: &'a str,
}

/// A line the edit dropped, numbered in the old content.
struct RemovedLine<'a> {
    line_no: usize,
    text: &'a str,
}

/// Refuses an edit that weakens tests, naming every offending line and reason.
///
/// Callers pass the tool name so the message reads `fs_edit: ...` / `fs_write: ...`,
/// the workspace-relative path, and both revisions. When the target is not test
/// code the gate is a no-op, so ordinary source edits never pay for it.
pub(super) fn ensure_no_test_weakening(
    tool: &str,
    path: &str,
    old: &str,
    new: &str,
) -> Result<(), String> {
    if !is_test_target(path, old, new) {
        return Ok(());
    }

    let (added, removed) = line_diff(old, new);
    let mut violations: Vec<String> = Vec::new();

    for line in &added {
        if is_comment_line(line.text) {
            continue;
        }
        if line.text.trim_start().starts_with(IGNORE_ATTR) {
            violations.push(format!(
                "added line {}: `{}` — adding #[ignore] silently disables the test it annotates",
                line.line_no,
                snippet(line.text)
            ));
        }
        if let Some(stub) = STUB_MARKERS
            .iter()
            .find(|marker| line.text.contains(**marker))
        {
            violations.push(format!(
                "added line {}: `{}` — `{}` leaves behaviour unimplemented instead of fixing it",
                line.line_no,
                snippet(line.text),
                stub.trim_end_matches('(')
            ));
        }
    }

    for line in net_losses(&removed, &added, |text| {
        text.trim_start().starts_with(SHOULD_PANIC_ATTR)
    }) {
        violations.push(format!(
            "removed line {}: `{}` — dropping #[should_panic] removes the expected-panic assertion",
            line.line_no,
            snippet(line.text)
        ));
    }

    for line in net_losses(&removed, &added, is_assertion_line) {
        violations.push(format!(
            "removed line {}: `{}` — deleting assertions removes test coverage",
            line.line_no,
            snippet(line.text)
        ));
    }

    if violations.is_empty() {
        return Ok(());
    }

    let details: Vec<String> = violations
        .iter()
        .map(|entry| format!("  - {entry}"))
        .collect();
    Err(format!(
        "{tool}: test-weakening gate rejected this edit to '{path}':\n{}\nPass allow_test_weakening: true only if the weakening is intentional; the approval gate still applies.",
        details.join("\n")
    ))
}

/// True when the target is test code: a `tests/` path segment, a test-file name,
/// or either revision carrying a test marker.
fn is_test_target(path: &str, old: &str, new: &str) -> bool {
    if path_is_test_file(path) {
        return true;
    }
    TEST_MARKERS
        .iter()
        .any(|marker| old.contains(marker) || new.contains(marker))
}

fn path_is_test_file(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./");
    if trimmed
        .split('/')
        .any(|segment| segment == "tests" || segment == "tests.rs")
    {
        return true;
    }
    let file_name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    file_name.ends_with("tests.rs") || file_name.ends_with("_test.rs")
}

/// Best-effort multiset diff: lines present in `new` beyond the `old` count are
/// additions; lines left unmatched in `old` are removals. Unchanged lines are
/// never inspected, which keeps the gate scoped to this single edit.
fn line_diff<'a>(old: &'a str, new: &'a str) -> (Vec<AddedLine<'a>>, Vec<RemovedLine<'a>>) {
    use std::collections::HashMap;

    let mut unmatched: HashMap<&str, usize> = HashMap::new();
    for line in old.lines() {
        *unmatched.entry(line).or_default() += 1;
    }

    let mut added = Vec::new();
    for (idx, line) in new.lines().enumerate() {
        match unmatched.get_mut(line) {
            Some(count) if *count > 0 => *count -= 1,
            _ => added.push(AddedLine {
                line_no: idx + 1,
                text: line,
            }),
        }
    }

    let mut removed = Vec::new();
    if !unmatched.is_empty() {
        for (idx, line) in old.lines().enumerate() {
            if let Some(count) = unmatched.get_mut(line).filter(|count| **count > 0) {
                *count -= 1;
                removed.push(RemovedLine {
                    line_no: idx + 1,
                    text: line,
                });
            }
        }
    }

    (added, removed)
}

/// Removed lines of one kind that the edit did not replace with an equal number of
/// added lines of the same kind. Re-wording an assertion therefore passes, while
/// deleting one does not.
fn net_losses<'a, 'b>(
    removed: &'b [RemovedLine<'a>],
    added: &[AddedLine<'a>],
    matches: impl Fn(&str) -> bool,
) -> Vec<&'b RemovedLine<'a>> {
    let removed_hits: Vec<&RemovedLine<'a>> = removed
        .iter()
        .filter(|line| !is_comment_line(line.text) && matches(line.text))
        .collect();
    let added_hits = added
        .iter()
        .filter(|line| !is_comment_line(line.text) && matches(line.text))
        .count();
    let loss = removed_hits.len().saturating_sub(added_hits);
    if loss == 0 {
        return Vec::new();
    }
    // When an edit rewords the head of a group and deletes the tail, the deleted
    // lines are the last ones, so quote from the end.
    let quoted = loss.min(MAX_QUOTED_LINES);
    let start = removed_hits.len() - quoted;
    removed_hits[start..].to_vec()
}

fn is_assertion_line(text: &str) -> bool {
    ASSERT_MARKERS.iter().any(|marker| text.contains(marker))
}

/// Comment-only lines carry no behaviour, so a comment that mentions `todo!()` or
/// an assertion must not trip the gate.
fn is_comment_line(text: &str) -> bool {
    let trimmed = text.trim_start();
    trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("*/")
}

fn snippet(text: &str) -> String {
    cap_tool_output(text.trim().to_string(), SNIPPET_MAX_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_FILE: &str = r#"#[cfg(test)]
mod tests {
    #[test]
    fn it_works() {
        assert_eq!(1, 1);
    }
}
"#;

    /// Positive case: untouched test files and non-test sources never trip the gate.
    #[test]
    fn non_test_targets_and_unchanged_test_lines_pass() {
        let plain = "fn main() {\n    todo!()\n}\n";
        ensure_no_test_weakening("fs_edit", "src/main.rs", plain, plain)
            .expect("non-test file must pass");
        ensure_no_test_weakening("fs_edit", "src/main.rs", "", plain)
            .expect("a stub in non-test code must pass");

        ensure_no_test_weakening("fs_edit", "src/lib.rs", TEST_FILE, TEST_FILE)
            .expect("an unchanged test file must pass");
    }

    /// Reverse case: adding `#[ignore]` to a test file is refused with the line.
    #[test]
    fn added_ignore_attribute_is_rejected_with_line_and_reason() {
        let old = "    #[test]\n    fn it_works() {\n";
        let new = "    #[test]\n    #[ignore]\n    fn it_works() {\n";
        let err = ensure_no_test_weakening("fs_edit", "crates/x/src/tests.rs", old, new)
            .expect_err("adding #[ignore] must be rejected");
        // The gate quotes the added line and explains why.
        assert!(err.contains("added line 2"), "got {err}");
        assert!(err.contains("#[ignore]"), "got {err}");
        assert!(err.contains("silently disables"), "got {err}");
        assert!(err.contains("allow_test_weakening: true"), "got {err}");

        // And the minimal replay over just the changed snippets reports the same line.
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("adding #[ignore] must be rejected");
        assert!(err.contains("added line 2"), "got {err}");
    }

    /// Reduction is not weakening: deleting `#[ignore]` re-enables a test.
    #[test]
    fn removed_ignore_attribute_is_allowed() {
        let old = "    #[test]\n    #[ignore]\n    fn it_works() {\n";
        let new = "    #[test]\n    fn it_works() {\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("removing #[ignore] must be allowed");
    }

    /// Reverse case: a deleted assertion line is refused.
    #[test]
    fn removed_assertion_is_rejected() {
        let old = "#[cfg(test)]\nmod tests {\n    fn it_works() {\n        assert_eq!(1, 1);\n    }\n}\n";
        let new = "#[cfg(test)]\nmod tests {\n    fn it_works() {\n    }\n}\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("deleting an assertion must be rejected");
        assert!(err.contains("removed line 4"), "got {err}");
        assert!(err.contains("assert_eq!"), "got {err}");
        assert!(err.contains("test coverage"), "got {err}");
    }

    /// Re-wording an assertion keeps the count, so it is not a deletion.
    #[test]
    fn reworded_assertion_is_allowed() {
        let old = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(1, 1);\n    }\n}\n";
        let new = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(1, 1, \"one equals one\");\n    }\n}\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("re-wording an assertion must be allowed");
    }

    /// Two assertions replaced by one is still a net loss.
    #[test]
    fn net_assertion_loss_is_rejected() {
        let old = "#[cfg(test)]\nmod tests {\n        assert_eq!(a, b);\n        assert!(flag);\n}\n";
        let new = "#[cfg(test)]\nmod tests {\n        assert_eq!(a, b, \"sum\");\n}\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("dropping one of two assertions must be rejected");
        assert!(err.contains("removed line 4"), "got {err}");
    }

    /// Reverse case: dropping `#[should_panic]` removes the panic expectation.
    #[test]
    fn removed_should_panic_is_rejected() {
        let old = "    #[test]\n    #[should_panic]\n    fn it_panics() {\n";
        let new = "    #[test]\n    fn it_panics() {\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("removing #[should_panic] must be rejected");
        assert!(err.contains("removed line 2"), "got {err}");
        assert!(err.contains("#[should_panic]"), "got {err}");
        assert!(err.contains("expected-panic"), "got {err}");
    }

    /// Changing the expected panic message keeps one `#[should_panic]`, so it passes.
    #[test]
    fn reworded_should_panic_is_allowed() {
        let old = "    #[test]\n    #[should_panic(expected = \"old\")]\n    fn it_panics() {\n";
        let new = "    #[test]\n    #[should_panic(expected = \"new\")]\n    fn it_panics() {\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("re-wording the panic message must be allowed");
    }

    /// Reverse case: a new stub macro inside test code is refused.
    #[test]
    fn added_stub_macro_is_rejected() {
        let old = "    #[test]\n    fn it_works() {\n        let value = compute();\n    }\n";
        let new = "    #[test]\n    fn it_works() {\n        todo!();\n    }\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("adding todo!() must be rejected");
        assert!(err.contains("added line 3"), "got {err}");
        assert!(err.contains("todo!"), "got {err}");
        assert!(err.contains("unimplemented"), "got {err}");

        for stub in ["unimplemented!()", "unreachable!()"] {
            let body = format!("    #[test]\n    fn it_works() {{\n        {stub}\n    }}\n");
            let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, &body)
                .expect_err("adding a stub macro must be rejected");
            assert!(err.contains(stub.trim_end_matches('(')), "got {err}");
        }
    }

    /// A comment that merely mentions a stub macro is not a stub.
    #[test]
    fn comments_mentioning_stubs_or_ignores_are_ignored() {
        let old = "    #[test]\n    fn it_works() {\n        let value = compute();\n    }\n";
        let new =
            "    #[test]\n    fn it_works() {\n        // later: implement with todo!()\n        let value = compute();\n    }\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("a comment must not trip the gate");

        let old = "    #[test]\n";
        let new = "    // we could #[ignore] this later\n    #[test]\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("a commented #[ignore] must not trip the gate");
    }

    /// Path-only detection: a `tests/` file with no inline markers is still test code.
    #[test]
    fn path_detection_covers_tests_directories_and_test_file_names() {
        assert!(is_test_target("crates/x/tests/integration.rs", "", ""));
        assert!(is_test_target("crates\\x\\tests\\integration.rs", "", ""));
        assert!(is_test_target("src/tools/tests.rs", "", ""));
        assert!(is_test_target("src/foo_tests.rs", "", ""));
        assert!(!is_test_target("src/main.rs", "", "fn main() {}"));

        let err = ensure_no_test_weakening(
            "fs_write",
            "crates/x/tests/integration.rs",
            "",
            "fn helper() {\n    todo!()\n}\n",
        )
        .expect_err("a new stub inside tests/ must be rejected");
        assert!(err.contains("added line 2"), "got {err}");
    }

    /// Diff scope: an old `#[ignore]` that already shipped never trips the gate even
    /// though it is still present in the new revision.
    #[test]
    fn pre_existing_ignored_tests_do_not_trip_the_gate() {
        let content = "#[test]\n#[ignore]\nfn slow() {}\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", content, content)
            .expect("a pre-existing #[ignore] must not be reported");
        let new = format!("{content}\n#[test]\nfn fast() {{}}\n");
        ensure_no_test_weakening("fs_edit", "src/lib.rs", content, &new)
            .expect("adding a live test must not be reported");
    }
}
