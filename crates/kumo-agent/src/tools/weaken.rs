//! Diff-scoped guard against edits that quietly weaken tests or stub out code.
//!
//! This repository already ships ignored and `should_panic` tests, so scanning a
//! whole file (or the whole repository) would raise false positives. The gate
//! therefore inspects only the lines a single edit adds or removes:
//!
//! * added `#[ignore]` / `cfg_attr(..., ignore)` disables a test that used to run;
//! * a removed `#[should_panic]` that the edit does not replace drops the panic
//!   expectation;
//! * assertion lines that disappear without a same-kind replacement remove coverage;
//! * an added tautology (`assert!(true)`, `assert_eq!(x, x)`) is a deleted assertion
//!   in disguise;
//! * an added `todo!()` / `unimplemented!()` leaves the implementation unwritten.
//!
//! Removing `#[ignore]` is a *strengthening* move and stays allowed.

use std::collections::HashMap;

use super::core::cap_tool_output;

/// How many offending lines are quoted in the rejection message.
const MAX_QUOTED_LINES: usize = 3;
/// Byte budget for a quoted source line, so one long line cannot flood the message.
const SNIPPET_MAX_BYTES: usize = 160;

/// Content markers that make a file count as test code even when the path is not
/// under a `tests/` directory (inline `#[cfg(test)] mod tests` is the common case).
const TEST_MARKERS: &[&str] = &["#[test]", "#[tokio::test]", "#[cfg(test)]", "mod tests"];
/// Macros that express an assertion. Order matters: the longest form wins so
/// `assert_eq!` is never counted as `assert!`.
const ASSERT_MARKERS: &[&str] = &[
    "assert_eq!",
    "assert_ne!",
    "assert_matches!",
    "debug_assert_eq!",
    "debug_assert_ne!",
    "debug_assert!",
    "assert!",
];
/// Stub macros that leave behaviour unimplemented.
const STUB_MARKERS: &[&str] = &["todo!(", "unimplemented!(", "unreachable!("];
/// `unreachable!()` states a real invariant and is how a match arm legitimately
/// ends, so production sources may use it. `todo!()`/`unimplemented!()` never mean
/// "finished", so they are refused everywhere.
const PRODUCTION_EXEMPT_STUBS: &[&str] = &["unreachable!("];
/// Extensions whose files count as code for the stub rule. Documentation and data
/// files may mention `todo!()` without changing behaviour.
const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "luau", "lua", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "c", "cc", "cpp",
    "cxx", "h", "hpp", "cs", "java", "kt", "swift", "rb", "sh", "ps1",
];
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

/// Refuses an edit that weakens tests or stubs out code, naming every offending
/// line and reason.
///
/// Callers pass the tool name so the message reads `fs_edit: ...` / `fs_write: ...`,
/// the workspace-relative path, and both revisions. Targets that are neither test
/// code nor source code (docs, data) are not gated at all.
pub(super) fn ensure_no_test_weakening(
    tool: &str,
    path: &str,
    old: &str,
    new: &str,
) -> Result<(), String> {
    let is_test = is_test_target(path, old, new);
    let is_source = is_source_file(path);
    if !is_test && !is_source {
        return Ok(());
    }

    let (added, removed) = line_diff(old, new);
    let mut violations: Vec<String> = Vec::new();
    // Assertions the edit removed, keyed by macro and leading arguments with the
    // optional message dropped. An added line that matches one of these is a
    // re-wording of the same assertion, not a new one.
    let mut rewritable: Vec<(&'static str, String)> = removed
        .iter()
        .filter_map(|line| assertion_shape(code_only(line.text)))
        .collect();

    for line in &added {
        let code = code_only(line.text);
        if code.trim().is_empty() {
            continue;
        }
        if is_test && adds_ignore_attribute(code) {
            violations.push(format!(
                "added line {}: `{}` — adding #[ignore] silently disables the test it annotates",
                line.line_no,
                snippet(line.text)
            ));
        }
        if let Some(stub) = stub_macro(code) {
            if is_test || !PRODUCTION_EXEMPT_STUBS.contains(&stub) {
                violations.push(format!(
                    "added line {}: `{}` — `{}` leaves behaviour unimplemented instead of implementing it",
                    line.line_no,
                    snippet(line.text),
                    stub.trim_end_matches('(')
                ));
            }
        }
        if is_test && is_degenerate_assertion(code) && !rewrites_removed(code, &mut rewritable) {
            violations.push(format!(
                "added line {}: `{}` — this assertion cannot fail, so it replaces coverage instead of adding it",
                line.line_no,
                snippet(line.text)
            ));
        }
    }

    if is_test {
        for (line, _kind) in net_losses(&removed, &added, should_panic_kind) {
            violations.push(format!(
                "removed line {}: `{}` — dropping #[should_panic] removes the expected-panic assertion",
                line.line_no,
                snippet(line.text)
            ));
        }

        for (line, kind) in net_losses(&removed, &added, assertion_kind) {
            violations.push(format!(
                "removed line {}: `{}` — deleting a `{}` assertion removes test coverage",
                line.line_no,
                snippet(line.text),
                kind
            ));
        }
    }

    if violations.is_empty() {
        return Ok(());
    }

    let details: Vec<String> = violations
        .iter()
        .map(|entry| format!("  - {entry}"))
        .collect();
    Err(format!(
        "{tool}: test-weakening gate rejected this edit to '{path}':\n{}\nPass allow_test_weakening: true only if the weakening is intentional; the flag is visible in the write's approval prompt.",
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

/// True for files whose contents are code, so the stub rule can apply outside tests.
fn is_source_file(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let file_name = normalized.rsplit('/').next().unwrap_or(&normalized);
    match file_name.rsplit_once('.') {
        Some((_, extension)) => SOURCE_EXTENSIONS
            .iter()
            .any(|candidate| extension.eq_ignore_ascii_case(candidate)),
        None => false,
    }
}

/// Best-effort multiset diff: lines present in `new` beyond the `old` count are
/// additions; lines left unmatched in `old` are removals. Unchanged lines are
/// never inspected, which keeps the gate scoped to this single edit.
fn line_diff<'a>(old: &'a str, new: &'a str) -> (Vec<AddedLine<'a>>, Vec<RemovedLine<'a>>) {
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
    for (idx, line) in old.lines().enumerate() {
        if let Some(count) = unmatched.get_mut(line).filter(|count| **count > 0) {
            *count -= 1;
            removed.push(RemovedLine {
                line_no: idx + 1,
                text: line,
            });
        }
    }

    (added, removed)
}

/// Removed lines that the edit did not replace with an added line of the same
/// kind. Re-wording (or moving) a line therefore passes, while deleting one does
/// not, and the quoted line is always one that truly lost its partner.
fn net_losses<'a, 'b>(
    removed: &'b [RemovedLine<'a>],
    added: &[AddedLine<'a>],
    kind: impl Fn(&str) -> Option<&'static str>,
) -> Vec<(&'b RemovedLine<'a>, &'static str)> {
    let mut added_counts: HashMap<&'static str, usize> = HashMap::new();
    for line in added {
        if let Some(kind) = kind(code_only(line.text)) {
            *added_counts.entry(kind).or_default() += 1;
        }
    }

    let mut losses = Vec::new();
    for line in removed {
        let Some(kind) = kind(code_only(line.text)) else {
            continue;
        };
        match added_counts.get_mut(kind) {
            Some(count) if *count > 0 => *count -= 1,
            _ => losses.push((line, kind)),
        }
    }
    losses.into_iter().take(MAX_QUOTED_LINES).collect()
}

fn should_panic_kind(code: &str) -> Option<&'static str> {
    code.contains(SHOULD_PANIC_ATTR).then_some("#[should_panic]")
}

fn assertion_kind(code: &str) -> Option<&'static str> {
    ASSERT_MARKERS
        .iter()
        .copied()
        .find(|marker| code.contains(marker))
}

/// Finds the stub macro in a code line, if any.
fn stub_macro(code: &str) -> Option<&'static str> {
    STUB_MARKERS.iter().copied().find(|marker| code.contains(marker))
}

/// Recognizes an `#[ignore]` that any spelling would honor: the plain attribute, a
/// one-line `#[test] #[ignore]`, and the conditional `cfg_attr(..., ignore)` form.
fn adds_ignore_attribute(code: &str) -> bool {
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains(IGNORE_ATTR)
        || compact.contains("#![ignore")
        || (compact.contains("cfg_attr") && compact.contains("ignore"))
}

/// Recognizes an assertion that cannot fail: `assert!(true)`, `assert_eq!(x, x)`,
/// `assert!(1 == 1)` and their debug variants (optionally with a message argument).
///
/// Identical arguments are rejected even when they are calls, because a model can
/// launder a deleted check that way; a test that legitimately compares two
/// successive calls can pass `allow_test_weakening: true`.
fn is_degenerate_assertion(code: &str) -> bool {
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    for marker in ASSERT_MARKERS {
        let Some((_, rest)) = compact.split_once(marker) else {
            continue;
        };
        let Some(args) = macro_args(rest) else {
            continue;
        };
        let parts = top_level_args(args);
        let first = parts.first().copied().unwrap_or("");
        if first.is_empty() {
            continue;
        }
        if matches!(*marker, "assert_eq!" | "assert_ne!") {
            if parts.len() >= 2 && parts[1] == first {
                return true;
            }
            continue;
        }
        if first == "true" || first == "!false" {
            return true;
        }
        if let Some((left, right)) = first.split_once("==") {
            if left == right && !left.is_empty() {
                return true;
            }
        }
    }
    false
}

/// Returns the argument list of a macro call whose text starts at `(`.
fn macro_args(rest: &str) -> Option<&str> {
    let body = rest.strip_prefix('(')?;
    let mut depth = 1usize;
    for (idx, ch) in body.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&body[..idx]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Splits a macro argument list on top-level commas.
fn top_level_args(args: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in args.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(args[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = args[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

/// Identical-argument shape of an assertion call, ignoring the optional message
/// argument. `assert_eq!(a, b)` and `assert_eq!(a, b, "why")` produce the same
/// shape, which is how a message-only re-write is told apart from a new check.
fn assertion_shape(code: &str) -> Option<(&'static str, String)> {
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    for marker in ASSERT_MARKERS {
        let Some((_, rest)) = compact.split_once(*marker) else {
            continue;
        };
        let Some(args) = macro_args(rest) else {
            continue;
        };
        let parts = top_level_args(args);
        let take = if matches!(*marker, "assert_eq!" | "assert_ne!") {
            2
        } else {
            1
        };
        let arguments: Vec<&str> = parts.into_iter().take(take).collect();
        if arguments.is_empty() {
            return None;
        }
        return Some((*marker, arguments.join(",")));
    }
    None
}

/// Consumes one removed assertion with the same shape, so an added line that only
/// re-writes an existing assertion (e.g. adds a failure message) is not treated as
/// a brand-new tautology. A genuinely new degenerate assertion has no partner and
/// stays refused.
fn rewrites_removed(code: &str, rewritable: &mut Vec<(&'static str, String)>) -> bool {
    let Some(shape) = assertion_shape(code) else {
        return false;
    };
    match rewritable.iter().position(|candidate| *candidate == shape) {
        Some(index) => {
            rewritable.remove(index);
            true
        }
        None => false,
    }
}

/// Cuts a trailing line comment, so code that merely *mentions* `todo!()` or an
/// assertion in prose is not mistaken for the real thing. Whole-line comments
/// collapse to an empty string and are skipped by every caller.
fn code_only(text: &str) -> &str {
    let trimmed = text.trim_start();
    if trimmed.starts_with("/*") || trimmed.starts_with('*') {
        return "";
    }
    match text.find("//") {
        Some(idx) => &text[..idx],
        None => text,
    }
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

    /// Positive case: untouched test files and non-code files never trip the gate.
    #[test]
    fn non_test_targets_and_unchanged_test_lines_pass() {
        let plain = "fn main() {\n    todo!()\n}\n";
        ensure_no_test_weakening("fs_edit", "docs/guide.md", plain, plain)
            .expect("documentation is not gated");
        ensure_no_test_weakening("fs_edit", "src/lib.rs", TEST_FILE, TEST_FILE)
            .expect("an unchanged test file must pass");
    }

    /// Reverse case: a stub added to production source is refused, because
    /// "stub the impl, keep the test green" is the same weakening one level up.
    #[test]
    fn added_stub_in_production_source_is_rejected() {
        let old = "fn work() -> u32 {\n    1\n}\n";
        for stub in ["todo!()", "unimplemented!()"] {
            let new = format!("fn work() -> u32 {{\n    {stub}\n}}\n");
            let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, &new)
                .expect_err("a production stub must be rejected");
            assert!(err.contains("added line 2"), "got {err}");
            assert!(err.contains(stub.trim_end_matches('(')), "got {err}");
            assert!(err.contains("allow_test_weakening: true"), "got {err}");
        }
    }

    /// `unreachable!()` states an invariant in production code, so it stays allowed
    /// there — and is still refused in a test file.
    #[test]
    fn unreachable_is_exempt_in_production_but_not_in_tests() {
        let old = "match kind {\n    0 => 1,\n    _ => 2,\n}\n";
        let new = "match kind {\n    0 => 1,\n    _ => unreachable!(),\n}\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("unreachable!() is a valid production invariant");

        let old = "    #[test]\n    fn it_works() {\n        let v = 1;\n    }\n";
        let new = "    #[test]\n    fn it_works() {\n        unreachable!();\n    }\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("a stub inside a test must be rejected");
        assert!(err.contains("unreachable!"), "got {err}");
    }

    /// Reverse case: adding `#[ignore]` is refused with the line and reason.
    #[test]
    fn added_ignore_attribute_is_rejected_with_line_and_reason() {
        let old = "    #[test]\n    fn it_works() {\n";
        let new = "    #[test]\n    #[ignore]\n    fn it_works() {\n";
        let err = ensure_no_test_weakening("fs_edit", "crates/x/src/tests.rs", old, new)
            .expect_err("adding #[ignore] must be rejected");
        assert!(err.contains("added line 2"), "got {err}");
        assert!(err.contains("#[ignore]"), "got {err}");
        assert!(err.contains("silently disables"), "got {err}");
        assert!(err.contains("allow_test_weakening: true"), "got {err}");
    }

    /// Escapes around the `starts_with` form: a one-line pair of attributes and the
    /// conditional `cfg_attr` spelling both disable a test.
    #[test]
    fn alternate_ignore_spellings_are_rejected() {
        let old = "    #[test]\n    fn it_works() {\n";
        let new = "    #[test] #[ignore]\n    fn it_works() {\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("a one-line #[test] #[ignore] must be rejected");
        assert!(err.contains("#[ignore]"), "got {err}");

        let old = "    #[test]\n    fn it_works() {\n";
        let new = "    #[cfg_attr(test, ignore)]\n    #[test]\n    fn it_works() {\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("cfg_attr(..., ignore) must be rejected");
        assert!(err.contains("#[ignore]"), "got {err}");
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

    /// Re-wording an assertion keeps the kind, so it is not a deletion.
    #[test]
    fn reworded_assertion_is_allowed() {
        let old = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(1, 1);\n    }\n}\n";
        let new = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(1, 1, \"one equals one\");\n    }\n}\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("re-wording an assertion must be allowed");
    }

    /// A different macro on the same line count is not a replacement: the deleted
    /// `assert!` is the line that gets quoted, not the re-worded `assert_eq!`.
    #[test]
    fn net_assertion_loss_quotes_the_unmatched_line() {
        let old = "#[cfg(test)]\nmod tests {\n        assert_eq!(a, b);\n        assert!(flag);\n}\n";
        let new = "#[cfg(test)]\nmod tests {\n        assert_eq!(a, b, \"sum\");\n}\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("dropping one of two assertions must be rejected");
        assert!(err.contains("removed line 4"), "got {err}");
        assert!(err.contains("assert!(flag)"), "got {err}");
        assert!(
            !err.contains("removed line 3"),
            "the re-worded assertion must not be reported: {err}"
        );
    }

    /// Reverse case: swapping an assertion for a tautology keeps the line count but
    /// removes the check, so the added tautology is refused.
    #[test]
    fn degenerate_assertions_are_rejected() {
        let old = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(v, 42);\n    }\n}\n";
        for replacement in [
            "assert!(true)",
            "assert_eq!(v, v)",
            "assert_eq!(1, 1, \"always\")",
            "assert!(1 == 1)",
        ] {
            let new = format!("#[cfg(test)]\nmod tests {{\n    fn t() {{\n        {replacement};\n    }}\n}}\n");
            let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, &new)
                .expect_err("a tautological assertion must be rejected");
            assert!(err.contains("cannot fail"), "got {err}");
            assert!(err.contains("added line 4"), "got {err}");
        }

        // A real assertion in the same slot still passes.
        let new = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(v, 43);\n    }\n}\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("a real assertion must pass");
    }

    /// A tautology added on top of an existing assertion is still refused: nothing
    /// was removed for it to re-write.
    #[test]
    fn new_degenerate_assertion_is_still_rejected() {
        let old = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(v, 42);\n    }\n}\n";
        let new = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(v, 42);\n        assert!(true);\n    }\n}\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("a new tautology must be rejected");
        assert!(err.contains("cannot fail"), "got {err}");
        assert!(err.contains("added line 5"), "got {err}");
    }

    /// A re-write only launders when the arguments match: a tautology that also
    /// changes the compared values is a new assertion, not a message edit.
    #[test]
    fn degenerate_assertion_must_match_the_removed_shape() {
        let old = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(v, 42);\n    }\n}\n";
        let new = "#[cfg(test)]\nmod tests {\n    fn t() {\n        assert_eq!(v, v, \"always\");\n    }\n}\n";
        let err = ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect_err("a tautology with different arguments must be rejected");
        assert!(err.contains("cannot fail"), "got {err}");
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

    /// A prose comment that mentions a stub or an assertion is not the thing itself.
    #[test]
    fn comments_mentioning_stubs_or_assertions_are_ignored() {
        let old = "    #[test]\n    fn it_works() {\n        let value = compute();\n    }\n";
        let new = "    #[test]\n    fn it_works() {\n        // later: implement with todo!() and assert_eq!\n        let value = compute();\n    }\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("a comment must not trip the gate");

        let old = "#[cfg(test)]\nmod tests {\n        run(); // assert_eq!(1, 2)\n}\n";
        let new = "#[cfg(test)]\nmod tests {\n}\n";
        ensure_no_test_weakening("fs_edit", "src/lib.rs", old, new)
            .expect("a comment tail must not count as an assertion");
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
