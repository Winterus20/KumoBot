//! QA role for `bot_delegate`: a fixed verification prompt plus a fail-closed
//! parsing of the sub-turn's structured verdict.
//!
//! A QA pass never edits anything. It receives the caller's declaration
//! (changed files + the verification command that must pass), runs that
//! command in its own sub-turn — through the normal Approval Gate, never
//! around it — and answers with exactly one JSON object:
//!
//! `{"verdict":"pass|fail","command":"…","exit_code":N,"reason":"…","evidence":"…"}`
//!
//! Everything here fails closed: a missing, malformed, or self-contradicting
//! answer is a `fail`, so an unverified delegation can never read as done.

use serde_json::{json, Value};

/// The only `bot_delegate` role this build understands.
pub(crate) const QA_ROLE: &str = "qa";

/// Tail budget for evidence handed back to the calling bot. A failing
/// assertion is nearly always at the end of the output, so the tail is kept
/// and the head is dropped.
const EVIDENCE_PREVIEW_CHARS: usize = 2000;

/// Markers the Approval Gate leaves in a tool result when it blocks a call
/// (see `policy::map_approval_status` and the finite-timeout denial). A QA
/// pass that hit one of these never ran its command, so the verdict is
/// forced to `fail` with `reason: "approval required"`.
const APPROVAL_BLOCK_MARKERS: [&str; 5] = [
    "pending_approval:",
    "Action denied by user",
    "Approval expired",
    "onay zaman aşımı",
    "approval timed out",
];

/// Declared inputs of one QA pass.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct QaRequest {
    /// Files the caller claims to have changed (advisory in the prompt).
    pub(crate) changed_files: Vec<String>,
    /// The command whose exit code decides the verdict.
    pub(crate) verify_command: Option<String>,
}

/// The structured answer, normalized to this crate's own shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QaVerdict {
    pub(crate) passed: bool,
    pub(crate) command: String,
    pub(crate) exit_code: Option<i64>,
    pub(crate) reason: String,
    pub(crate) evidence: String,
}

impl QaVerdict {
    fn new(
        passed: bool,
        command: String,
        exit_code: Option<i64>,
        reason: String,
        evidence: String,
    ) -> Self {
        Self {
            passed,
            command,
            exit_code,
            reason,
            evidence,
        }
    }

    fn fail(
        command: String,
        exit_code: Option<i64>,
        reason: impl Into<String>,
        evidence: String,
    ) -> Self {
        Self::new(false, command, exit_code, reason.into(), evidence)
    }
}

/// Reads the optional `role` argument of `bot_delegate`.
///
/// `Ok(None)` keeps the historical plain-delegation behavior: an absent role,
/// an explicit `null`, or an empty string all mean "no role". An unknown
/// value is rejected here, before any sub-turn is spawned, rather than
/// silently degrading to a plain delegation the caller did not ask for.
pub(crate) fn parse_role(args: &Value) -> Result<Option<QaRequest>, String> {
    let Some(raw) = args.get("role") else {
        return Ok(None);
    };
    let Some(role) = raw.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if !role.eq_ignore_ascii_case(QA_ROLE) {
        return Err(format!(
            "bot_delegate: unknown role '{role}'; the only supported role is \"qa\" \
             (omit the field for a plain delegation)"
        ));
    }
    Ok(Some(QaRequest {
        changed_files: parse_changed_files(args),
        verify_command: args
            .get("verify_command")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }))
}

fn parse_changed_files(args: &Value) -> Vec<String> {
    args.get("changed_files")
        .and_then(Value::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The fixed verification prompt a QA sub-turn runs on.
///
/// Static except for the caller's inputs, and deliberately restrictive: one
/// command, run exactly as declared, through the normal Approval Gate. A
/// prompt that let the verifier choose its own command would let it pass
/// itself on weaker evidence than the caller promised.
pub(crate) fn qa_prompt(request: &QaRequest, declaration: &str) -> String {
    let files = if request.changed_files.is_empty() {
        "- (none declared)".to_string()
    } else {
        request
            .changed_files
            .iter()
            .map(|file| format!("- {file}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let command = request
        .verify_command
        .as_deref()
        .unwrap_or("(none declared)");
    format!(
        "You are the QA verifier for a delegated task. Do not implement, edit, or improve \
         anything: verify and report only.\n\
         \n\
         Caller's declaration (what was done and what must be checked):\n\
         <declaration>\n\
         {declaration}\n\
         </declaration>\n\
         \n\
         Changed files claimed by the caller:\n\
         {files}\n\
         \n\
         Verification command declared by the caller:\n\
         `{command}`\n\
         \n\
         How to verify:\n\
         1. Read the claimed changed files and confirm the change is really there.\n\
         2. Run the declared verification command exactly as written with `shell_exec` and \
         read the reported `exit_code`. Never rewrite, weaken, or substitute the command.\n\
         3. Approvals are not yours to skip: if the Approval Gate asks and the call is denied, \
         expires, or stays pending, stop trying and report `fail`. A command you did not get \
         to run is never a pass.\n\
         4. If the command cannot run at all, still answer with a verdict (`fail`) and put the \
         blocking reason in `reason`.\n\
         \n\
         Answer with exactly one JSON object and nothing else:\n\
         {{\"verdict\":\"pass|fail\",\"command\":\"<command you actually ran>\",\
         \"exit_code\":<exit code or null>,\"reason\":\"<one line>\",\
         \"evidence\":\"<trimmed output tail>\"}}\n\
         \n\
         Rules: `pass` only when you ran the command in this turn and saw exit code 0. \
         `fail` for a non-zero exit code, an unrun command, missing evidence, or any doubt. \
         `exit_code` is the observed shell exit code, never a guess."
    )
}

/// Extracts the structured verdict from the sub-turn's final reply.
///
/// Fail-closed by construction: prose, a missing object, an unparsable
/// object, an unknown `verdict` value, or a `pass` with no observed zero
/// exit code all end up as `fail`.
pub(crate) fn parse_verdict(reply: &str) -> QaVerdict {
    for candidate in extract_json_objects(reply) {
        let Ok(value) = serde_json::from_str::<Value>(candidate) else {
            continue;
        };
        if value.get("verdict").is_some_and(Value::is_string) {
            return normalize_verdict(&value, reply);
        }
    }
    QaVerdict::fail(
        String::new(),
        None,
        "qa produced no verdict",
        tail_preview(reply, EVIDENCE_PREVIEW_CHARS),
    )
}

fn normalize_verdict(value: &Value, reply: &str) -> QaVerdict {
    let verdict_raw = value
        .get("verdict")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let command = value
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let exit_code = exit_code_of(value);
    let reason = value
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let evidence = value
        .get("evidence")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    // The reply itself is the fallback evidence, so a silent verdict still
    // carries what the verifier actually said.
    let evidence = if evidence.is_empty() {
        tail_preview(reply, EVIDENCE_PREVIEW_CHARS)
    } else {
        evidence
    };
    match verdict_raw.as_str() {
        "pass" if exit_code == Some(0) => QaVerdict::new(
            true,
            command,
            exit_code,
            if reason.is_empty() {
                "verification command exited 0".to_string()
            } else {
                reason
            },
            evidence,
        ),
        "pass" => QaVerdict::fail(
            command,
            exit_code,
            "qa claimed pass without an observed zero exit code",
            evidence,
        ),
        "fail" => QaVerdict::fail(
            command,
            exit_code,
            if reason.is_empty() {
                "qa reported fail"
            } else {
                reason.as_str()
            }
            .to_string(),
            evidence,
        ),
        _ => QaVerdict::fail(
            command,
            exit_code,
            "qa produced no verdict",
            tail_preview(reply, EVIDENCE_PREVIEW_CHARS),
        ),
    }
}

/// Accepts the documented integer and also a numeric string, because models
/// routinely quote `"exit_code": "1"`.
fn exit_code_of(value: &Value) -> Option<i64> {
    match value.get("exit_code") {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// Every balanced `{…}` slice of `text`, in order.
///
/// A brace scanner rather than a "find the first `{` and parse to the end"
/// attempt: the verdict is usually quoted inside prose or a code block, and
/// a greedy slice would swallow the trailing commentary.
fn extract_json_objects(text: &str) -> Vec<&str> {
    let mut objects = Vec::new();
    let mut start: Option<usize> = None;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(idx);
                }
                depth += 1;
            }
            '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if let Some(begin) = start.take() {
                        objects.push(&text[begin..idx + ch.len_utf8()]);
                    }
                }
            }
            _ => {}
        }
    }
    objects
}

/// The last `limit` characters of `text`, marked when the head was dropped.
fn tail_preview(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    let total = trimmed.chars().count();
    if total <= limit {
        return trimmed.to_string();
    }
    let tail: String = trimmed.chars().skip(total - limit).collect();
    format!("… ({total} chars, head dropped)\n{tail}")
}

/// True when a tool result carries an Approval Gate block.
///
/// The caller passes the tool results the QA sub-turn produced; a match means
/// the command never ran, which is a verdict failure with its own reason —
/// never a silent approval and never a pass.
pub(crate) fn approval_blocker(tool_results: &[String]) -> Option<String> {
    for text in tool_results {
        if let Some(marker) = APPROVAL_BLOCK_MARKERS
            .iter()
            .find(|marker| text.contains(*marker))
        {
            let line = text
                .lines()
                .find(|line| line.contains(*marker))
                .unwrap_or(text)
                .trim();
            return Some(format!("{marker} | {line}"));
        }
    }
    None
}

/// The fail-closed verdict for a sub-turn whose command never ran.
pub(crate) fn approval_required(command: &str, detail: &str) -> QaVerdict {
    QaVerdict::fail(
        command.to_string(),
        None,
        "approval required",
        detail.to_string(),
    )
}

/// The machine-readable decision, exactly the four documented fields plus the
/// verdict word (keys sorted as documented so a caller can match on them).
pub(crate) fn verdict_json(verdict: &QaVerdict) -> Value {
    json!({
        "verdict": if verdict.passed { "pass" } else { "fail" },
        "command": verdict.command,
        "exit_code": verdict.exit_code,
        "reason": verdict.reason,
        "evidence": evidence_preview(&verdict.evidence),
    })
}

fn evidence_preview(evidence: &str) -> String {
    tail_preview(evidence, EVIDENCE_PREVIEW_CHARS)
}

/// The repair guidance the calling bot sees when QA failed.
///
/// Names the command, the exit code, and the evidence tail, and states the
/// only completion condition that matters: this command passing.
pub(crate) fn fail_report(verdict: &QaVerdict) -> String {
    let command = if verdict.command.is_empty() {
        "(no command reported)".to_string()
    } else {
        format!("`{}`", verdict.command)
    };
    let exit_code = verdict
        .exit_code
        .map(|code| code.to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let evidence = evidence_preview(&verdict.evidence);
    let evidence = if evidence.is_empty() {
        "(no output captured)".to_string()
    } else {
        evidence
    };
    format!(
        "QA verdict: fail\n\
         command: {command}\n\
         exit_code: {exit_code}\n\
         reason: {reason}\n\
         evidence (tail):\n\
         {evidence}\n\
         \n\
         Fix the failure, then re-run that exact command through bot_delegate with \
         role=\"qa\". This work is not done until this command passes.\n",
        reason = verdict.reason
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn absent_null_and_empty_roles_mean_no_role() {
        for args in [
            json!({ "target_bot": "Worker", "prompt": "go" }),
            json!({ "target_bot": "Worker", "prompt": "go", "role": null }),
            json!({ "target_bot": "Worker", "prompt": "go", "role": "   " }),
        ] {
            assert_eq!(parse_role(&args).unwrap(), None, "args: {args}");
        }
    }

    #[test]
    fn qa_role_carries_declared_files_and_command() {
        let args = json!({
            "target_bot": "Worker",
            "prompt": "go",
            "role": "QA",
            "changed_files": ["crates/kumo-agent/src/qa_role.rs", "  ", 7],
            "verify_command": "cargo test -p kumo-agent"
        });
        let request = parse_role(&args).unwrap().expect("qa role");
        assert_eq!(
            request.changed_files,
            vec!["crates/kumo-agent/src/qa_role.rs".to_string()]
        );
        assert_eq!(
            request.verify_command.as_deref(),
            Some("cargo test -p kumo-agent")
        );
    }

    #[test]
    fn unknown_role_is_rejected_before_any_sub_turn() {
        let err = parse_role(&json!({ "target_bot": "W", "prompt": "p", "role": "reviewer" }))
            .expect_err("unknown role must be refused");
        assert!(err.contains("unknown role 'reviewer'"), "{err}");
        assert!(err.contains("\"qa\""), "{err}");
    }

    #[test]
    fn qa_prompt_names_files_declaration_and_command() {
        let request = QaRequest {
            changed_files: vec!["crates/a.rs".to_string()],
            verify_command: Some("cargo test -p kumo-agent".to_string()),
        };
        let prompt = qa_prompt(&request, "Changed a.rs and ran nothing yet");
        assert!(prompt.contains("- crates/a.rs"), "{prompt}");
        assert!(
            prompt.contains("Changed a.rs and ran nothing yet"),
            "{prompt}"
        );
        assert!(prompt.contains("`cargo test -p kumo-agent`"), "{prompt}");
        assert!(prompt.contains("\"verdict\":\"pass|fail\""), "{prompt}");
        // The verifier is told not to route around the gate.
        assert!(
            prompt.contains("Approvals are not yours to skip"),
            "{prompt}"
        );
    }

    #[test]
    fn qa_prompt_without_a_declared_command_says_so() {
        let prompt = qa_prompt(&QaRequest::default(), "did something");
        assert!(prompt.contains("(none declared)"), "{prompt}");
    }

    #[test]
    fn pass_verdict_with_zero_exit_code_is_accepted() {
        let reply = "Ran it.\n{\"verdict\":\"pass\",\"command\":\"cargo test -p kumo-agent\",\
                     \"exit_code\":0,\"reason\":\"all green\",\"evidence\":\"test result: ok\"}\nDone.";
        let verdict = parse_verdict(reply);
        assert!(verdict.passed, "{verdict:?}");
        assert_eq!(verdict.exit_code, Some(0));
        assert_eq!(verdict.command, "cargo test -p kumo-agent");
        assert_eq!(verdict.reason, "all green");
    }

    #[test]
    fn prose_without_a_json_object_is_fail_closed() {
        let verdict = parse_verdict("Everything looks good to me, ship it.");
        assert!(!verdict.passed);
        assert_eq!(verdict.reason, "qa produced no verdict");
        assert!(verdict.evidence.contains("ship it"), "{verdict:?}");
    }

    #[test]
    fn pass_without_an_observed_zero_exit_code_is_fail_closed() {
        // A claimed pass with a non-zero code contradicts itself.
        let verdict = parse_verdict(
            r#"{"verdict":"pass","command":"cargo test","exit_code":1,"reason":"?","evidence":""}"#,
        );
        assert!(!verdict.passed, "{verdict:?}");
        assert_eq!(
            verdict.reason,
            "qa claimed pass without an observed zero exit code"
        );

        // A pass with no exit code at all means the command was never observed.
        let verdict =
            parse_verdict(r#"{"verdict":"pass","command":"cargo test","reason":"looks fine"}"#);
        assert!(!verdict.passed, "{verdict:?}");
        assert_eq!(verdict.exit_code, None);
        assert_eq!(
            verdict.reason,
            "qa claimed pass without an observed zero exit code"
        );
    }

    #[test]
    fn numeric_string_exit_code_is_understood() {
        let verdict = parse_verdict(
            r#"{"verdict":"pass","command":"cargo test","exit_code":"0","evidence":"ok"}"#,
        );
        assert!(verdict.passed, "{verdict:?}");
        assert_eq!(verdict.exit_code, Some(0));
    }

    #[test]
    fn fail_verdict_keeps_command_code_reason_and_evidence() {
        let verdict = parse_verdict(
            r#"{"verdict":"fail","command":"cargo test -p kumo-agent","exit_code":101,
                "reason":"one test failed","evidence":"test failure in qa_role.rs"}"#,
        );
        assert!(!verdict.passed);
        assert_eq!(verdict.exit_code, Some(101));
        assert_eq!(verdict.reason, "one test failed");
        assert!(verdict.evidence.contains("qa_role.rs"));
    }

    #[test]
    fn unknown_verdict_word_is_fail_closed() {
        let verdict = parse_verdict(
            r#"{"verdict":"maybe","command":"cargo test","exit_code":0,"reason":"?","evidence":""}"#,
        );
        assert!(!verdict.passed, "{verdict:?}");
        assert_eq!(verdict.reason, "qa produced no verdict");
    }

    #[test]
    fn verdict_json_matches_the_documented_shape() {
        let verdict = QaVerdict::new(
            false,
            "cargo test -p kumo-agent".to_string(),
            Some(101),
            "one test failed".to_string(),
            "test failure".to_string(),
        );
        let value = verdict_json(&verdict);
        assert_eq!(value["verdict"], json!("fail"));
        assert_eq!(value["command"], json!("cargo test -p kumo-agent"));
        assert_eq!(value["exit_code"], json!(101));
        assert_eq!(value["reason"], json!("one test failed"));
        assert_eq!(value["evidence"], json!("test failure"));
        assert_eq!(value.as_object().map(|o| o.len()), Some(5));
    }

    #[test]
    fn fail_report_names_command_exit_code_evidence_tail_and_done_condition() {
        let long_output = format!("{}the assertion that failed", "x".repeat(5000));
        let verdict = QaVerdict::new(
            false,
            "cargo test -p kumo-agent".to_string(),
            Some(101),
            "one test failed".to_string(),
            long_output,
        );
        let report = fail_report(&verdict);
        assert!(report.contains("`cargo test -p kumo-agent`"), "{report}");
        assert!(report.contains("exit_code: 101"), "{report}");
        assert!(report.contains("the assertion that failed"), "{report}");
        assert!(report.contains("head dropped"), "{report}");
        assert!(
            report.contains("This work is not done until this command passes."),
            "{report}"
        );
    }

    #[test]
    fn approval_block_markers_are_detected() {
        for marker in [
            "pending_approval:apr_1 (timed out waiting for decision)",
            "Action denied by user (approval_id=apr_2)",
            "Approval expired (approval_id=apr_3)",
            "onay zaman aşımı (5 sn) — işlem reddedildi",
        ] {
            let results = vec!["exit_code: 0".to_string(), marker.to_string()];
            let blocker = approval_blocker(&results).expect("marker must be detected");
            assert!(!blocker.is_empty(), "{marker}");
        }
        let clean = vec!["{\"exit_code\":0}".to_string()];
        assert!(approval_blocker(&clean).is_none());
    }

    #[test]
    fn approval_required_verdict_is_a_fail_with_its_own_reason() {
        let verdict = approval_required("cargo test -p kumo-agent", "pending_approval | ...");
        assert!(!verdict.passed);
        assert_eq!(verdict.reason, "approval required");
        assert_eq!(verdict.command, "cargo test -p kumo-agent");
        assert_eq!(verdict.exit_code, None);
    }

    #[test]
    fn brace_scanner_ignores_braces_inside_strings() {
        let objects = extract_json_objects(r#"{"evidence":"a } brace","verdict":"fail"}"#);
        assert_eq!(objects.len(), 1, "{objects:?}");
        assert_eq!(objects[0], r#"{"evidence":"a } brace","verdict":"fail"}"#);
    }
}
