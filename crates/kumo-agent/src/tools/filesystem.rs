use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

use super::core::{append_truncation_marker, cap_tool_output, DEFAULT_TOOL_OUTPUT_MAX_BYTES};

/// Upper bound on how much of a file `fs_read` will scan while selecting lines.
/// Ranged reads of larger files get an explicit error pointing at
/// `shell_exec` (tail/sed/cut). This also bounds per-line memory, since a file
/// with no newlines is read as one line.
const MAX_FS_READ_SCAN_BYTES: u64 = 16 * 1024 * 1024;

/// Cap on how many extra lines `fs_read` will scan just to report a total.
const MAX_COUNT_LINES: usize = 1_000_000;

/// Executes `fs_glob`: walks the workspace and returns paths matching the pattern.
///
/// Both reads are read-only, so neither requires the approval gate. The walk is bounded
/// by `limit` and skips `.git` and `target`, which would otherwise dominate results.
pub fn exec_fs_glob(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let pattern = args
        .get("pattern")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_glob requires string 'pattern'".to_string())?;
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return Err("fs_glob requires a non-empty 'pattern'".to_string());
    }

    let base = match args.get("path").and_then(|v| v.as_str()) {
        Some(p) if !p.trim().is_empty() => resolve_workspace_path(workspace_root, p)?,
        _ => workspace_root.to_path_buf(),
    };
    if !base.is_dir() {
        return Err(format!("fs_glob: '{}' is not a directory", base.display()));
    }

    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(200)
        .clamp(1, 1000) as usize;

    let matcher = SimplePattern::new(pattern)?;
    let mut matches = Vec::new();
    let mut truncated = false;

    // Bound the walk itself, not just the result: the pattern may match only a few
    // files while the tree still holds hundreds of thousands.
    for path in collect_files(&base, 200_000) {
        let rel = path.strip_prefix(workspace_root).unwrap_or(&path);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if !matcher.matches(&rel_str) {
            continue;
        }
        if matches.len() >= limit {
            truncated = true;
            break;
        }
        matches.push(rel_str);
    }

    matches.sort();
    if matches.is_empty() {
        return Ok(format!("no files match '{pattern}'"));
    }

    let mut out = format!("{} file(s) matching '{pattern}':\n", matches.len());
    for m in &matches {
        out.push_str(m);
        out.push('\n');
    }
    if truncated {
        out.push_str(&format!(
            "\n[truncated at {limit} paths; narrow the pattern or raise 'limit']"
        ));
    }
    Ok(out)
}

/// Executes `fs_grep`: regex-searches file contents and returns `path:line: text`.
pub fn exec_fs_grep(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let pattern = args
        .get("pattern")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_grep requires string 'pattern'".to_string())?;

    let base = match args.get("path").and_then(|v| v.as_str()) {
        Some(p) if !p.trim().is_empty() => resolve_workspace_path(workspace_root, p)?,
        _ => workspace_root.to_path_buf(),
    };
    if !base.exists() {
        return Err(format!("fs_grep: '{}' does not exist", base.display()));
    }

    let ignore_case = args
        .get("ignore_case")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let re = regex::RegexBuilder::new(pattern)
        .case_insensitive(ignore_case)
        .build()
        .map_err(|e| format!("fs_grep: invalid pattern '{pattern}': {e}"))?;

    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(100)
        .clamp(1, 500) as usize;

    let include = match args.get("include").and_then(|v| v.as_str()) {
        Some(p) if !p.trim().is_empty() => Some(SimplePattern::new(p.trim())?),
        _ => None,
    };

    let mut out = String::new();
    let mut hits = 0usize;
    let mut truncated = false;

    let files = if base.is_file() {
        vec![base.clone()]
    } else {
        collect_files(&base, 200_000)
    };

    for path in files {
        let rel = path.strip_prefix(workspace_root).unwrap_or(&path);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if let Some(pat) = &include {
            if !pat.matches_path_or_name(&rel_str) {
                continue;
            }
        }

        // Skip anything that is clearly not text; a match inside a binary is noise.
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => continue,
        };
        if bytes.iter().take(8192).any(|b| *b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);

        for (idx, line) in text.lines().enumerate() {
            if !re.is_match(line) {
                continue;
            }
            if hits >= limit {
                truncated = true;
                break;
            }
            let trimmed: String = line.trim().chars().take(400).collect();
            out.push_str(&format!("{rel_str}:{}: {trimmed}\n", idx + 1));
            hits += 1;
        }
        if truncated {
            break;
        }
    }

    if hits == 0 {
        return Ok(format!("no matches for '{pattern}'"));
    }
    if truncated {
        out.push_str(&format!(
            "\n[truncated at {limit} matches; narrow the pattern or raise 'limit']"
        ));
    }
    Ok(out)
}

/// Collects regular files under `root`, skipping noise directories and never following
/// symlinks. Bounded by `max_files` so a pathological tree cannot exhaust memory.
fn collect_files(root: &Path, max_files: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= max_files {
            break;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            // A single unreadable directory must not abort the whole search.
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if !is_skipped_dir(&path) {
                    stack.push(path);
                }
            } else if meta.is_file() {
                out.push(path);
                if out.len() >= max_files {
                    break;
                }
            }
        }
    }
    out
}

/// Directories that never carry useful source and would swamp a walk.
fn is_skipped_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| matches!(n, ".git" | "target" | "node_modules" | ".kumo-data"))
}

/// Minimal glob supporting `*`, `?`, `**` and character classes.
///
/// Deliberately not a full glob crate: the workspace patterns that matter are the
/// `**/*.ext` and `dir/*.ext` forms, and this keeps the dependency surface flat.
pub(crate) struct SimplePattern {
    regex: regex::Regex,
}

impl SimplePattern {
    pub(crate) fn new(pattern: &str) -> Result<Self, String> {
        let mut out = String::from("^");
        let chars: Vec<char> = pattern.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '*' => {
                    if chars.get(i + 1) == Some(&'*') {
                        // `**/` spans directories, `**` alone matches anything.
                        if chars.get(i + 2) == Some(&'/') {
                            out.push_str("(?:[^/]+/)*");
                            i += 3;
                        } else {
                            out.push_str(".*");
                            i += 2;
                        }
                    } else {
                        out.push_str("[^/]*");
                        i += 1;
                    }
                }
                '?' => {
                    out.push_str("[^/]");
                    i += 1;
                }
                '[' => {
                    // Copy a character class through, closing on the first `]`.
                    let start = i;
                    i += 1;
                    if chars.get(i) == Some(&'!') {
                        i += 1;
                    }
                    while i < chars.len() && chars[i] != ']' {
                        i += 1;
                    }
                    if i >= chars.len() {
                        return Err(format!("fs pattern '{pattern}': unclosed '['"));
                    }
                    let mut class: String = chars[start + 1..i].iter().collect();
                    if let Some(rest) = class.strip_prefix('!') {
                        class = format!("^{rest}");
                    }
                    out.push('[');
                    out.push_str(&class);
                    out.push(']');
                    i += 1;
                }
                c => {
                    out.push_str(&regex::escape(&c.to_string()));
                    i += 1;
                }
            }
        }
        out.push('$');
        let regex = regex::Regex::new(&out).map_err(|e| format!("fs pattern '{pattern}': {e}"))?;
        Ok(Self { regex })
    }

    pub(crate) fn matches(&self, path: &str) -> bool {
        self.regex.is_match(path)
    }

    /// Include filters are conventionally written against the file name (`*.rs`), not the
    /// full relative path, so match either. Without this `include: "*.rs"` would silently
    /// skip every file in a subdirectory.
    fn matches_path_or_name(&self, path: &str) -> bool {
        if self.regex.is_match(path) {
            return true;
        }
        match path.rsplit_once('/') {
            Some((_, name)) => self.regex.is_match(name),
            None => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Workspace paths
// ---------------------------------------------------------------------------

/// Resolves a user/model-supplied path strictly within `workspace_root`, rejecting traversal outside it.
pub fn resolve_workspace_path(workspace_root: &Path, raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("path must not be empty".to_string());
    }

    let candidate = Path::new(trimmed);
    let root_abs =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());

    let rel = if candidate.is_absolute() {
        let cand_abs = std::fs::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf());
        if cand_abs.starts_with(&root_abs) {
            cand_abs
                .strip_prefix(&root_abs)
                .map_err(|e| format!("invalid path: {e}"))?
                .to_path_buf()
        } else {
            return Err(format!(
                "path '{raw_path}' escapes workspace root '{}'",
                workspace_root.display()
            ));
        }
    } else {
        candidate.to_path_buf()
    };

    let mut normalized = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => normalized.push(seg),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err(format!("path '{raw_path}' escapes workspace root via '..'"));
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("invalid path prefix in '{raw_path}'"));
            }
        }
    }

    Ok(workspace_root.join(normalized))
}

// ---------------------------------------------------------------------------
// fs_read
// ---------------------------------------------------------------------------

/// Unbounded-budget variant kept for tests and embedders; the dispatcher calls the capped
/// form directly so a single tool result can never exceed the model's budget.
#[allow(dead_code)]
pub async fn exec_fs_read(workspace_root: &Path, args: &Value) -> Result<String, String> {
    exec_fs_read_capped(workspace_root, args, DEFAULT_TOOL_OUTPUT_MAX_BYTES).await
}

/// Reads a file with line selection applied *before* the byte budget, so line
/// ranges past the byte cap still work. Output is truncated on a char boundary
/// with an explicit marker carrying the file's total line count.
pub async fn exec_fs_read_capped(
    workspace_root: &Path,
    args: &Value,
    max_output_bytes: usize,
) -> Result<String, String> {
    let path_str = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_read requires string 'path'".to_string())?;
    let target = resolve_workspace_path(workspace_root, path_str)?;
    let start_line = parse_line_arg(args, "start_line")?;
    let end_line = parse_line_arg(args, "end_line")?;
    if let (Some(start), Some(end)) = (start_line, end_line) {
        if end < start {
            return Err(format!(
                "fs_read: end_line ({end}) must be >= start_line ({start})"
            ));
        }
    }

    let max_output_bytes = max_output_bytes.max(1);
    let meta = tokio::fs::metadata(&target)
        .await
        .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
    if meta.is_dir() {
        return Err(format!(
            "'{}' is a directory, not a file; use shell_exec to list it",
            target.display()
        ));
    }
    let file_len = meta.len();

    if start_line.is_none() && end_line.is_none() {
        if file_len <= max_output_bytes as u64 || file_len > MAX_FS_READ_SCAN_BYTES {
            // Fits as-is, or too large to line-scan: raw text with a byte marker.
            return read_whole_file_capped(&target, max_output_bytes, file_len).await;
        }
        // Would be truncated: switch to the numbered form so the model gets
        // line numbers, the total line count, and a range to continue from.
        return read_line_range(&target, path_str, Some(1), None, max_output_bytes, file_len).await;
    }
    read_line_range(
        &target,
        path_str,
        start_line,
        end_line,
        max_output_bytes,
        file_len,
    )
    .await
}

fn parse_line_arg(args: &Value, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let raw = value.as_u64().ok_or_else(|| {
                format!("fs_read: '{key}' must be a positive integer (got {value})")
            })?;
            if raw < 1 {
                return Err(format!("fs_read: '{key}' must be >= 1 (got {raw})"));
            }
            Ok(Some(raw as usize))
        }
    }
}

/// Returns the length of the longest prefix of `bytes` that does not end in an
/// incomplete UTF-8 sequence. Used so a byte-budget cut never emits a dangling
/// U+FFFD for a sequence we chopped in half.
pub(crate) fn utf8_safe_prefix_len(bytes: &[u8]) -> usize {
    let len = bytes.len();
    for back in 1..=len.min(4) {
        let idx = len - back;
        let b = bytes[idx];
        if b < 0x80 {
            return len;
        }
        if b & 0xC0 == 0x80 {
            continue;
        }
        let sequence_len = if b & 0xE0 == 0xC0 {
            2
        } else if b & 0xF0 == 0xE0 {
            3
        } else if b & 0xF8 == 0xF0 {
            4
        } else {
            return len;
        };
        return if back < sequence_len { idx } else { len };
    }
    len
}

pub(crate) async fn read_whole_file_capped(
    target: &Path,
    max_output_bytes: usize,
    file_len: u64,
) -> Result<String, String> {
    let file = tokio::fs::File::open(target)
        .await
        .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
    let mut reader = BufReader::new(file);
    let mut kept: Vec<u8> = Vec::with_capacity(max_output_bytes.min(1 << 20));
    let mut truncated = false;

    loop {
        let remaining = max_output_bytes.saturating_sub(kept.len());
        if remaining == 0 {
            let mut probe = [0u8; 1];
            let read = reader
                .read(&mut probe)
                .await
                .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
            truncated = read > 0;
            break;
        }
        let mut chunk = vec![0u8; remaining.min(8192)];
        let read = reader
            .read(&mut chunk)
            .await
            .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
        if read == 0 {
            break;
        }
        kept.extend_from_slice(&chunk[..read]);
    }

    // Trim a sequence the budget chopped in half, then decode lossily so real
    // invalid bytes inside the file still render instead of dropping the rest.
    if truncated {
        kept.truncate(utf8_safe_prefix_len(&kept));
    }
    let mut text = String::from_utf8_lossy(&kept).into_owned();
    if truncated {
        let kept_len = kept.len();
        append_truncation_marker(&mut text, kept_len, Some(file_len as usize));
    }
    Ok(text)
}

async fn read_line_range(
    target: &Path,
    path_str: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
    max_output_bytes: usize,
    file_len: u64,
) -> Result<String, String> {
    let start = start_line.unwrap_or(1);
    let end = end_line.unwrap_or(usize::MAX);
    if file_len > MAX_FS_READ_SCAN_BYTES {
        return Err(format!(
            "fs_read: '{}' is {file_len} bytes, which exceeds the {MAX_FS_READ_SCAN_BYTES}-byte line-scan limit; use shell_exec (e.g. `sed -n '{start},+200p' FILE` or `tail -n 200 FILE`) to read that range, or fs_read without start_line/end_line to read the head",
            target.display()
        ));
    }

    let file = tokio::fs::File::open(target)
        .await
        .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
    let mut reader = BufReader::new(file);

    let mut line = Vec::new();
    let mut line_no = 0usize;
    let mut total_lines = 0usize;
    let mut reached_eof = false;
    let mut last_shown = start.saturating_sub(1);
    let mut out = String::new();
    let mut truncated = false;
    let mut clipped_line: Option<(usize, usize, usize)> = None;

    loop {
        line.clear();
        let read = reader
            .read_until(b'\n', &mut line)
            .await
            .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
        if read == 0 {
            reached_eof = true;
            total_lines = line_no;
            break;
        }
        line_no += 1;
        if line_no > end {
            // Requested range is satisfied; no need to scan the rest of the file.
            break;
        }
        if line_no < start {
            continue;
        }
        let mut raw: &[u8] = &line;
        while let Some(last) = raw.last() {
            if *last == b'\n' || *last == b'\r' {
                raw = &raw[..raw.len() - 1];
            } else {
                break;
            }
        }
        // Splitting on '\n' guarantees a char boundary; lossy decoding per line
        // therefore never shreds a multi-byte character across lines.
        let text = String::from_utf8_lossy(raw).into_owned();
        let prefix_len = line_no.to_string().len() + 2; // "{line_no}: "
        let separator = if out.is_empty() { 0 } else { 1 };
        let remaining = max_output_bytes.saturating_sub(out.len() + separator);
        if prefix_len + text.len() <= remaining {
            if separator == 1 {
                out.push('\n');
            }
            out.push_str(&line_no.to_string());
            out.push_str(": ");
            out.push_str(&text);
            last_shown = line_no;
            if line_no >= end {
                break;
            }
            continue;
        }
        truncated = true;
        // The line does not fit whole. Clip its head only when the line itself is
        // larger than the whole budget (otherwise stopping before it is cleaner
        // and the model can just request the next line range).
        let available = remaining.saturating_sub(prefix_len);
        let line_needs_clipping = out.is_empty() || text.len() > max_output_bytes;
        if line_needs_clipping && available >= 16 {
            let mut cut = available.min(text.len());
            while cut > 0 && !text.is_char_boundary(cut) {
                cut -= 1;
            }
            if separator == 1 {
                out.push('\n');
            }
            out.push_str(&line_no.to_string());
            out.push_str(": ");
            out.push_str(&text[..cut]);
            last_shown = line_no;
            clipped_line = Some((line_no, cut, text.len()));
        }
        break;
    }

    let mut count_capped = false;
    if !reached_eof {
        if truncated {
            // The marker reports the total line count, so finish counting —
            // bounded, so a pathological file cannot stall the tool call.
            let (extra, complete) =
                count_remaining_lines(&mut reader, target, MAX_COUNT_LINES).await?;
            total_lines = line_no + extra;
            count_capped = !complete;
        } else {
            // Range satisfied early and nothing was lost: the exact total is
            // irrelevant, so skip scanning the rest of a potentially large file.
            total_lines = line_no;
        }
    }

    if start > total_lines && !truncated {
        return Err(format!(
            "fs_read: start_line {start} is beyond end of file: '{}' has {total_lines} lines",
            target.display()
        ));
    }

    let line_count_label = if count_capped {
        format!("more than {total_lines}")
    } else {
        total_lines.to_string()
    };

    if truncated {
        match clipped_line {
            Some((line_number, kept_bytes, full_len)) => out.push_str(&format!(
                "\n\n[truncated: line {line_number} is {full_len} bytes; only the first {kept_bytes} bytes are shown (output limit {max_output_bytes}; '{}' has {line_count_label} lines). Use shell_exec with cut/sed to read the rest, or start_line={} to continue after it.]",
                path_str,
                line_number + 1
            )),
            None => out.push_str(&format!(
                "\n\n[truncated: kept {} bytes (output limit {max_output_bytes}); '{}' has {line_count_label} lines, showing lines {start}-{last_shown}. Re-run with start_line={} to continue.]",
                out.len(),
                path_str,
                last_shown + 1
            )),
        }
    }

    Ok(out)
}

/// Counts the newline-terminated records left in `reader`, without buffering
/// them, up to `max_lines`. Returns `(counted, reached_eof)`.
async fn count_remaining_lines(
    reader: &mut BufReader<tokio::fs::File>,
    target: &Path,
    max_lines: usize,
) -> Result<(usize, bool), String> {
    let mut scratch = Vec::new();
    let mut count = 0usize;
    loop {
        if count >= max_lines {
            return Ok((count, false));
        }
        scratch.clear();
        let read = reader
            .read_until(b'\n', &mut scratch)
            .await
            .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
        if read == 0 {
            return Ok((count, true));
        }
        count += 1;
    }
}

pub async fn exec_fs_write(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let path_str = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_write requires string 'path'".to_string())?;
    let content = args
        .get("content")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_write requires string 'content'".to_string())?;

    let target = resolve_workspace_path(workspace_root, path_str)?;
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("failed to create parent directory: {e}"))?;
    }
    tokio::fs::write(&target, content.as_bytes())
        .await
        .map_err(|e| format!("failed to write '{}': {e}", target.display()))?;

    Ok(json!({
        "ok": true,
        "path": path_str,
        "bytes_written": content.len(),
    })
    .to_string())
}

// ---------------------------------------------------------------------------
// fs_edit
// ---------------------------------------------------------------------------

/// Replaces `old_string` with `new_string` in a single file. Returns a short
/// summary instead of the file contents, so a one-line change costs one line.
pub fn exec_fs_edit(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let path_str = args
        .get("path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_edit requires string 'path'".to_string())?;
    let old_string = args
        .get("old_string")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_edit requires string 'old_string'".to_string())?;
    let new_string = args
        .get("new_string")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "fs_edit requires string 'new_string'".to_string())?;
    let replace_all = match args.get("replace_all") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(other) => {
            return Err(format!(
                "fs_edit: 'replace_all' must be a boolean (got {other})"
            ))
        }
    };

    if old_string.is_empty() {
        return Err("fs_edit: 'old_string' must not be empty".to_string());
    }
    if old_string == new_string {
        return Err(
            "fs_edit: 'old_string' and 'new_string' are identical; nothing to change".to_string(),
        );
    }

    let target = resolve_workspace_path(workspace_root, path_str)?;
    let content = std::fs::read_to_string(&target).map_err(|e| {
        format!(
            "fs_edit: failed to read '{}' as UTF-8 text: {e}",
            target.display()
        )
    })?;

    let occurrences = content.match_indices(old_string).count();
    if occurrences == 0 {
        return Err(format!(
            "fs_edit: old_string not found in '{path_str}' (0 occurrences). {}. Provide the exact text including indentation.",
            differing_context(&content, old_string)
        ));
    }
    if occurrences > 1 && !replace_all {
        let first_line = line_of_offset(&content, content.find(old_string).unwrap_or(0));
        return Err(format!(
            "fs_edit: old_string occurs {occurrences} times in '{path_str}' (first at line {first_line}); include more surrounding context to make it unique, or set replace_all=true to replace all {occurrences} occurrences"
        ));
    }

    let first_match_line = line_of_offset(&content, content.find(old_string).unwrap_or(0));
    let updated = if replace_all {
        content.replace(old_string, new_string)
    } else {
        content.replacen(old_string, new_string, 1)
    };
    if updated == content {
        return Ok(format!("fs_edit: no changes applied to '{path_str}'"));
    }
    std::fs::write(&target, updated.as_bytes())
        .map_err(|e| format!("fs_edit: failed to write '{}': {e}", target.display()))?;

    if replace_all && occurrences > 1 {
        Ok(format!(
            "fs_edit: replaced {occurrences} occurrences of old_string in '{path_str}' (first at line {first_match_line}); file is now {} bytes",
            updated.len()
        ))
    } else {
        Ok(format!(
            "fs_edit: replaced 1 occurrence at line {first_match_line} in '{path_str}'; file is now {} bytes",
            updated.len()
        ))
    }
}

fn line_of_offset(content: &str, offset: usize) -> usize {
    content[..offset.min(content.len())]
        .bytes()
        .filter(|b| *b == b'\n')
        .count()
        + 1
}

/// Best-effort "nearest place the model probably meant" excerpt for a zero-match edit.
fn differing_context(content: &str, old_string: &str) -> String {
    let old_first_line = old_string.lines().next().unwrap_or("");
    let old_trimmed = old_first_line.trim();
    if !old_trimmed.is_empty() {
        if let Some(offset) = content.find(old_trimmed) {
            let line_no = line_of_offset(content, offset);
            return format!(
                "First differing context (line {line_no} matches the start of old_string): {}",
                excerpt_around_line(content, line_no, 2)
            );
        }
    }

    let trimmed_needle = old_string.trim();
    if !trimmed_needle.is_empty()
        && trimmed_needle != old_string
        && content.contains(trimmed_needle)
    {
        return "old_string matches only after trimming whitespace; check the indentation"
            .to_string();
    }

    if let Some((line_no, line, score)) = closest_line(content, old_trimmed) {
        if score >= 3 {
            let mut boundary = score.min(old_trimmed.len());
            while boundary > 0 && !old_trimmed.is_char_boundary(boundary) {
                boundary -= 1;
            }
            let shared_prefix = &old_trimmed[..boundary];
            return format!(
                "Closest line is {line_no}: `{}` which shares the prefix `{}` with old_string's first line `{old_trimmed}`; the remaining text differs. Context: {}",
                truncate_for_display(line, 200),
                truncate_for_display(shared_prefix, 120),
                excerpt_around_line(content, line_no, 1)
            );
        }
    }

    format!("File begins with: {}", excerpt_around_line(content, 1, 3))
}

/// Finds the line whose trimmed content shares the longest prefix with `needle`.
fn closest_line<'a>(content: &'a str, needle: &str) -> Option<(usize, &'a str, usize)> {
    if needle.is_empty() {
        return None;
    }
    let needle_bytes = needle.as_bytes();
    let mut best: Option<(usize, &str, usize)> = None;
    for (idx, line) in content.lines().enumerate() {
        let candidate = line.trim();
        let shared = candidate
            .bytes()
            .zip(needle_bytes.iter().copied())
            .take_while(|(a, b)| a == b)
            .count();
        if best.is_none_or(|(_, _, score)| shared > score) {
            best = Some((idx + 1, line, shared));
        }
    }
    best
}

fn truncate_for_display(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let clipped: String = text.chars().take(max_chars).collect();
    format!("{clipped}…")
}

fn excerpt_around_line(content: &str, line_no: usize, context: usize) -> String {
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return "<empty file>".to_string();
    }
    let first = line_no.saturating_sub(context).max(1);
    let last = (line_no + context).min(lines.len());
    let mut out = Vec::new();
    for number in first..=last {
        out.push(format!("{number}: {}", lines[number - 1]));
    }
    cap_tool_output(out.join("\n"), 1024)
}
