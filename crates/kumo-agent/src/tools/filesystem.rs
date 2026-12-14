use std::hash::{DefaultHasher, Hasher};
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

use super::core::{append_truncation_marker, cap_tool_output, DEFAULT_TOOL_OUTPUT_MAX_BYTES};
use super::weaken::ensure_no_test_weakening;

/// Upper bound on how much of a file `fs_read` will scan while selecting lines.
/// Ranged reads of larger files get an explicit error pointing at
/// `shell_exec` (tail/sed/cut). This also bounds per-line memory, since a file
/// with no newlines is read as one line.
const MAX_FS_READ_SCAN_BYTES: u64 = 16 * 1024 * 1024;

/// Hex characters in an `[path#hash]` anchor. Short enough to stay cheap in the
/// model's context, long enough that a collision within one session is implausible.
const ANCHOR_HASH_CHARS: usize = 12;

/// Writes into this workspace-root directory are operator configuration, not agent
/// output: a verification command recorded here would later run as an unapproved
/// shell command, so the file tools keep it read-only.
const PROTECTED_DIR: &str = ".kumo";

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

/// Incremental digest so a read hashes the bytes it streams instead of re-reading
/// the file afterwards. Hashing in a second pass would make a narrow read O(file)
/// and would describe a revision newer than the bytes handed to the model.
struct ContentHasher {
    inner: DefaultHasher,
}

impl ContentHasher {
    fn new() -> Self {
        Self {
            inner: DefaultHasher::new(),
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        // `Hasher::write` is a byte stream, so feeding lines one at a time produces
        // the same digest as one call over the concatenated bytes. Hashing a slice
        // via `Hash` would add a per-call length prefix and make line-by-line and
        // whole-file digests disagree.
        self.inner.write(bytes);
    }

    fn finish(self) -> String {
        let digest = format!("{:016x}", self.inner.finish());
        digest.chars().take(ANCHOR_HASH_CHARS).collect()
    }
}

/// Deterministic short digest of a byte slice.
///
/// `DefaultHasher` keeps this dependency-free; the value only has to detect that a
/// file changed within one session, so cross-toolchain stability is not claimed.
fn content_hash(bytes: &[u8]) -> String {
    let mut hasher = ContentHasher::new();
    hasher.update(bytes);
    hasher.finish()
}

/// `[path#hash]` anchor. `hash` is `None` only when the read could not cover the
/// whole file (truncated, or past the hash budget); the anchor then says so
/// instead of pretending the revision was verified.
fn format_anchor(path_str: &str, hash: Option<&str>, file_len: u64) -> String {
    match hash {
        Some(hash) => format!("[{path_str}#{hash}]"),
        None => format!("[{path_str}#hash-unavailable:{file_len}-bytes]"),
    }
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
            // Fits as-is, or too large to line-scan: raw text with a byte marker,
            // prefixed by the anchor the single read pass produced.
            let (raw, hash) = read_whole_file_capped(&target, max_output_bytes, file_len).await?;
            let anchor = format_anchor(path_str, hash.as_deref(), file_len);
            return Ok(format!("{anchor}\n{raw}"));
        }
        // Would be truncated: switch to the numbered form so the model gets
        // line numbers, the total line count, and a range to continue from.
        let (numbered, hash) =
            read_line_range(&target, path_str, Some(1), None, max_output_bytes, file_len).await?;
        let anchor = format_anchor(path_str, hash.as_deref(), file_len);
        return Ok(format!("{numbered}\n\n{anchor}"));
    }
    let (numbered, hash) = read_line_range(
        &target,
        path_str,
        start_line,
        end_line,
        max_output_bytes,
        file_len,
    )
    .await?;
    // Numbered lines stay byte-identical; the anchor rides after them so line
    // numbers remain what the model greps for.
    let anchor = format_anchor(path_str, hash.as_deref(), file_len);
    Ok(format!("{numbered}\n\n{anchor}"))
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
) -> Result<(String, Option<String>), String> {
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

    // Digest the bytes this pass actually read: a second read-back would make a
    // small read O(file) and could describe a newer revision than what is shown.
    let hash = if !truncated && kept.len() as u64 == file_len {
        Some(content_hash(&kept))
    } else {
        None
    };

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
    Ok((text, hash))
}

async fn read_line_range(
    target: &Path,
    path_str: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
    max_output_bytes: usize,
    file_len: u64,
) -> Result<(String, Option<String>), String> {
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
    let mut hasher = ContentHasher::new();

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
        // Hash every record the pass touches, so the anchor covers the whole file
        // without a second read.
        hasher.update(&line);
        if line_no > end {
            // Requested range is satisfied; the drain below still hashes the rest.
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

    if !reached_eof {
        // The output stopped early; finish the same single pass so the digest still
        // describes the whole file (and the total line count stays exact).
        let counted = drain_remaining_lines(&mut reader, target, &mut hasher).await?;
        total_lines = line_no + counted;
    }

    if start > total_lines && !truncated {
        return Err(format!(
            "fs_read: start_line {start} is beyond end of file: '{}' has {total_lines} lines",
            target.display()
        ));
    }

    if truncated {
        match clipped_line {
            Some((line_number, kept_bytes, full_len)) => out.push_str(&format!(
                "\n\n[truncated: line {line_number} is {full_len} bytes; only the first {kept_bytes} bytes are shown (output limit {max_output_bytes}; '{}' has {total_lines} lines). Use shell_exec with cut/sed to read the rest, or start_line={} to continue after it.]",
                path_str,
                line_number + 1
            )),
            None => out.push_str(&format!(
                "\n\n[truncated: kept {} bytes (output limit {max_output_bytes}); '{}' has {total_lines} lines, showing lines {start}-{last_shown}. Re-run with start_line={} to continue.]",
                out.len(),
                path_str,
                last_shown + 1
            )),
        }
    }

    Ok((out, Some(hasher.finish())))
}

/// Reads the rest of the file to the end, feeding the digest and counting records
/// without buffering them. Returns the record count.
async fn drain_remaining_lines(
    reader: &mut BufReader<tokio::fs::File>,
    target: &Path,
    hasher: &mut ContentHasher,
) -> Result<usize, String> {
    let mut scratch = Vec::new();
    let mut count = 0usize;
    loop {
        scratch.clear();
        let read = reader
            .read_until(b'\n', &mut scratch)
            .await
            .map_err(|e| format!("failed to read '{}': {e}", target.display()))?;
        if read == 0 {
            return Ok(count);
        }
        hasher.update(&scratch);
        count += 1;
    }
}

/// Reads an optional boolean argument, treating a missing or explicit `null` as
/// `false`. Errors name the tool so the model can retry with a correct payload.
fn parse_bool_arg(args: &Value, key: &str, tool: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(other) => Err(format!("{tool}: '{key}' must be a boolean (got {other})")),
    }
}

/// Refuses a write into the operator-managed configuration directory.
///
/// That directory holds verification commands the host reads back and runs on later
/// turns; an agent write there would turn an approved file write into an unapproved
/// shell command, so it stays read-only for the file tools. The check runs on the
/// normalized target, so `./.kumo/x`, `.KUMO/x` (Windows is case-insensitive) and
/// traversal spellings all land in the same place.
fn ensure_not_protected_path(
    tool: &str,
    path_str: &str,
    target: &Path,
    workspace_root: &Path,
    args: &Value,
) -> Result<bool, String> {
    let allow = parse_bool_arg(args, "allow_protected_write", tool)?;
    if is_protected_path(target, workspace_root) && !allow {
        return Err(format!(
            "{tool}: '{path_str}' is inside the operator-managed '{PROTECTED_DIR}' directory and the agent cannot write there. Commands recorded in that directory run as shell commands on later turns, so a file write would become an unapproved shell command. Use fs_read to inspect it; pass allow_protected_write: true only when an operator approved this exact change."
        ));
    }
    Ok(allow)
}

fn is_protected_path(target: &Path, workspace_root: &Path) -> bool {
    let Ok(relative) = target.strip_prefix(workspace_root) else {
        return false;
    };
    relative
        .components()
        .next()
        .and_then(|component| match component {
            Component::Normal(segment) => segment.to_str(),
            _ => None,
        })
        .is_some_and(|segment| segment.eq_ignore_ascii_case(PROTECTED_DIR))
}

/// Reads the revision on disk so a whole-file rewrite can be diffed against it.
///
/// Fails closed: an unreadable, non-UTF-8 or oversized previous revision would
/// leave the gate comparing against nothing, which is exactly the case where the
/// most assertions can vanish in a single call.
async fn previous_contents_for_gate(target: &Path) -> Result<Option<String>, String> {
    let meta = match tokio::fs::metadata(target).await {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(format!(
                "fs_write: cannot inspect '{}' to diff it against the new contents ({err}); the write is refused because the test-weakening gate could not run. Pass allow_test_weakening: true if replacing this file wholesale is intended.",
                target.display()
            ))
        }
    };
    if !meta.is_file() {
        // Not a regular file: the write itself will fail, so the gate has nothing to
        // compare against.
        return Ok(None);
    }
    if meta.len() > MAX_FS_READ_SCAN_BYTES {
        return Err(format!(
            "fs_write: '{}' is {} bytes, past the {MAX_FS_READ_SCAN_BYTES}-byte diff limit; the test-weakening gate cannot compare it, so the write is refused. Pass allow_test_weakening: true if replacing this file wholesale is intended.",
            target.display(),
            meta.len()
        ));
    }
    match tokio::fs::read_to_string(target).await {
        Ok(text) => Ok(Some(text)),
        Err(err) => Err(format!(
            "fs_write: cannot read '{}' as UTF-8 text to diff it against the new contents ({err}); the write is refused because the test-weakening gate could not run. Pass allow_test_weakening: true if replacing this file wholesale is intended.",
            target.display()
        )),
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
    let allow_test_weakening = parse_bool_arg(args, "allow_test_weakening", "fs_write")?;

    let target = resolve_workspace_path(workspace_root, path_str)?;
    let allow_protected_write =
        ensure_not_protected_path("fs_write", path_str, &target, workspace_root, args)?;

    // A whole-file write can delete assertions just as easily as an edit can, so
    // the same diff-scoped gate runs here, comparing the file on disk with the
    // payload. An unreadable previous revision is a refusal, never an empty diff.
    if !allow_test_weakening {
        let existing = previous_contents_for_gate(&target).await?;
        ensure_no_test_weakening("fs_write", path_str, existing.as_deref().unwrap_or(""), content)?;
    }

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
        "test_weakening_overridden": allow_test_weakening,
        "protected_write_overridden": allow_protected_write,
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
    let replace_all = parse_bool_arg(args, "replace_all", "fs_edit")?;
    let allow_test_weakening = parse_bool_arg(args, "allow_test_weakening", "fs_edit")?;
    let expect_hash = match args.get("expect_hash") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) if raw.contains("hash-unavailable") => {
            return Err(format!(
                "fs_edit: 'expect_hash' carries an fs_read 'hash-unavailable' marker, not a digest. That anchor is emitted when the read could not cover the whole file (over the {} MiB hash limit). Shrink the file first, or omit 'expect_hash'.",
                MAX_FS_READ_SCAN_BYTES / (1024 * 1024)
            ))
        }
        Some(Value::String(raw)) => Some(normalize_expect_hash(raw).ok_or_else(|| {
            format!(
                "fs_edit: 'expect_hash' must be a {ANCHOR_HASH_CHARS}-character hex content hash or an fs_read anchor like `[path#hash]` (got {raw:?})"
            )
        })?),
        Some(other) => {
            return Err(format!(
                "fs_edit: 'expect_hash' must be a string (got {other})"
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
    let allow_protected_write =
        ensure_not_protected_path("fs_edit", path_str, &target, workspace_root, args)?;
    let content = std::fs::read_to_string(&target).map_err(|e| {
        format!(
            "fs_edit: failed to read '{}' as UTF-8 text: {e}",
            target.display()
        )
    })?;

    // A stale anchor means the model is editing a revision it never saw; refuse
    // before any matching work so the failure is unambiguous.
    if let Some(expected) = &expect_hash {
        let current = content_hash(content.as_bytes());
        if current != expected.as_str() {
            return Err(format!(
                "fs_edit: stale anchor: expected #{expected}, current #{current} — re-read the file"
            ));
        }
    }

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
    // Diff-scoped guard: only the lines this edit adds or drops are inspected, so
    // ignored tests that already shipped never produce a false positive.
    if !allow_test_weakening {
        ensure_no_test_weakening("fs_edit", path_str, &content, &updated)?;
    }
    std::fs::write(&target, updated.as_bytes())
        .map_err(|e| format!("fs_edit: failed to write '{}': {e}", target.display()))?;

    let mut notes = String::new();
    if allow_test_weakening {
        notes.push_str(" (test-weakening gate overridden by allow_test_weakening:true)");
    }
    if allow_protected_write {
        notes.push_str(" (protected-path write allowed by allow_protected_write:true)");
    }
    // Hand the new digest back so a chained edit on the same file needs no extra read.
    let new_anchor = format!("[{path_str}#{}]", content_hash(updated.as_bytes()));
    if replace_all && occurrences > 1 {
        Ok(format!(
            "fs_edit: replaced {occurrences} occurrences of old_string in '{path_str}' (first at line {first_match_line}); file is now {} bytes; new anchor {new_anchor}{notes}",
            updated.len()
        ))
    } else {
        Ok(format!(
            "fs_edit: replaced 1 occurrence at line {first_match_line} in '{path_str}'; file is now {} bytes; new anchor {new_anchor}{notes}",
            updated.len()
        ))
    }
}

/// Accepts `abc123def456`, `#abc123def456`, or a full `[path#abc123def456]` anchor and
/// normalizes to lowercase hex. Anything else is rejected so a truncated hash can
/// never silently compare unequal.
fn normalize_expect_hash(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let tail = match trimmed.rsplit_once('#') {
        Some((_, tail)) => tail,
        None => trimmed,
    };
    let mut chars = tail.chars();
    let mut hex = String::with_capacity(ANCHOR_HASH_CHARS);
    while hex.len() < ANCHOR_HASH_CHARS {
        match chars.next() {
            Some(c) if c.is_ascii_hexdigit() => hex.push(c),
            _ => return None,
        }
    }
    let rest: String = chars.collect();
    if !rest.is_empty() && !rest.starts_with(']') {
        return None;
    }
    Some(hex.to_ascii_lowercase())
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        root: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "kumo_fs_{label}_{}_{}",
                std::process::id(),
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.root.join(name)
        }

        fn write(&self, name: &str, contents: &str) -> PathBuf {
            let path = self.path(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, contents).unwrap();
            path
        }

        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.path(name)).unwrap()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn hash_of(path: &std::path::Path) -> String {
        content_hash(&std::fs::read(path).unwrap())
    }

    /// Positive case: both output forms carry the same whole-file anchor, so a
    /// ranged read can still detect a later edit.
    #[tokio::test]
    async fn fs_read_anchor_covers_the_whole_file_in_both_forms() {
        let dir = TempDir::new("anchor_forms");
        dir.write("app.txt", "alpha\nbeta\ngamma\n");
        let expected = hash_of(&dir.path("app.txt"));

        let raw = exec_fs_read(&dir.root, &json!({ "path": "app.txt" }))
            .await
            .unwrap();
        let first_line = raw.lines().next().unwrap();
        assert_eq!(first_line, format!("[app.txt#{expected}]"), "got {raw}");
        assert!(raw.contains("alpha\nbeta\ngamma\n"), "got {raw}");

        // One line out of the middle still hashes the whole file.
        let numbered = exec_fs_read_capped(
            &dir.root,
            &json!({ "path": "app.txt", "start_line": 2, "end_line": 2 }),
            4096,
        )
        .await
        .unwrap();
        let (body, anchor) = numbered.rsplit_once("\n\n").expect("body and anchor");
        assert_eq!(body, "2: beta", "numbered lines must stay untouched");
        assert_eq!(anchor, format!("[app.txt#{expected}]"), "got {numbered}");

        // Editing the file changes the hash a later read would hand out.
        dir.write("app.txt", "alpha\nBETA\ngamma\n");
        assert_ne!(expected, hash_of(&dir.path("app.txt")));
    }

    /// The truncation marker keeps its place; the anchor rides after it.
    #[tokio::test]
    async fn truncated_numbered_read_keeps_anchor_after_the_marker() {
        let dir = TempDir::new("anchor_trunc");
        dir.write("app.txt", "alpha\nbeta\ngamma\ndelta\n");
        let expected = hash_of(&dir.path("app.txt"));
        let out = exec_fs_read_capped(&dir.root, &json!({ "path": "app.txt" }), 8)
            .await
            .unwrap();
        assert!(out.starts_with("1: alpha"), "got {out}");
        assert!(out.contains("[truncated:"), "got {out}");
        assert!(
            out.ends_with(&format!("[app.txt#{expected}]")),
            "got {out}"
        );
    }

    /// Files past the hash budget say so instead of pretending to be verified.
    #[tokio::test]
    async fn oversized_file_anchor_reports_the_hash_as_unavailable() {
        let dir = TempDir::new("anchor_oversize");
        let path = dir.path("big.txt");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(20 * 1024 * 1024).unwrap();
        drop(file);
        let out = exec_fs_read_capped(&dir.root, &json!({ "path": "big.txt" }), 32)
            .await
            .unwrap();
        assert_eq!(
            out.lines().next().unwrap(),
            "[big.txt#hash-unavailable:20971520-bytes]",
            "got {out}"
        );
    }

    /// Reverse case: an edit that arrives with a hash from before the file changed
    /// is refused and the file keeps its new contents.
    #[test]
    fn fs_edit_rejects_a_stale_anchor_without_writing() {
        let dir = TempDir::new("stale_anchor");
        dir.write("app.txt", "alpha\nbeta\n");
        let stale = hash_of(&dir.path("app.txt"));
        // Another writer touched the file after the read the model is holding.
        dir.write("app.txt", "alpha\nbeta\ngamma\n");
        let current = hash_of(&dir.path("app.txt"));

        let err = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "app.txt",
                "old_string": "beta",
                "new_string": "BETA",
                "expect_hash": stale,
            }),
        )
        .unwrap_err();
        assert!(
            err.contains(&format!(
                "stale anchor: expected #{stale}, current #{current} — re-read the file"
            )),
            "got {err}"
        );
        assert_eq!(dir.read("app.txt"), "alpha\nbeta\ngamma\n");
    }

    /// Positive case: a current hash (plain or a full anchor string) lets the edit
    /// through, and the file is written.
    #[test]
    fn fs_edit_accepts_a_current_anchor() {
        let dir = TempDir::new("current_anchor");
        dir.write("app.txt", "alpha\nbeta\n");
        let anchor = format!("[app.txt#{}]", hash_of(&dir.path("app.txt")));

        let out = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "app.txt",
                "old_string": "beta",
                "new_string": "BETA",
                "expect_hash": anchor,
            }),
        )
        .unwrap();
        assert!(out.contains("replaced 1 occurrence at line 2"), "got {out}");
        assert_eq!(dir.read("app.txt"), "alpha\nBETA\n");

        // The bare hex form is accepted too.
        let bare = hash_of(&dir.path("app.txt"));
        let out = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "app.txt",
                "old_string": "BETA",
                "new_string": "beta",
                "expect_hash": bare,
            }),
        )
        .unwrap();
        assert!(out.contains("replaced 1 occurrence at line 2"), "got {out}");
    }

    /// Reverse case: malformed hashes are rejected up front instead of compared.
    #[test]
    fn fs_edit_rejects_a_malformed_expect_hash() {
        let dir = TempDir::new("bad_hash");
        dir.write("app.txt", "alpha\nbeta\n");
        for bad in [json!("abc"), json!("abc123def45"), json!("zzzzzzzzzzzz"), json!(7)] {
            let err = exec_fs_edit(
                &dir.root,
                &json!({ "path": "app.txt", "old_string": "beta", "new_string": "BETA", "expect_hash": bad }),
            )
            .unwrap_err();
            assert!(err.contains("'expect_hash' must be"), "got {err}");
        }
        assert_eq!(dir.read("app.txt"), "alpha\nbeta\n");
    }

    /// Reverse case: adding `#[ignore]` to a test is refused; the override applies.
    #[test]
    fn fs_edit_gate_refuses_an_added_ignore_in_a_test_file() {
        let dir = TempDir::new("gate_ignore");
        let original = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn it_works() {\n        assert!(true);\n    }\n}\n";
        dir.write("src/lib.rs", original);

        let err = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "src/lib.rs",
                "old_string": "    #[test]\n    fn it_works",
                "new_string": "    #[test]\n    #[ignore]\n    fn it_works",
            }),
        )
        .unwrap_err();
        assert!(err.contains("test-weakening gate rejected"), "got {err}");
        assert!(err.contains("#[ignore]"), "got {err}");
        assert!(err.contains("added line 4"), "got {err}");
        assert_eq!(dir.read("src/lib.rs"), original);

        let out = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "src/lib.rs",
                "old_string": "    #[test]\n    fn it_works",
                "new_string": "    #[test]\n    #[ignore]\n    fn it_works",
                "allow_test_weakening": true,
            }),
        )
        .unwrap();
        assert!(out.contains("test-weakening gate overridden"), "got {out}");
        assert!(dir.read("src/lib.rs").contains("#[ignore]"));
    }

    /// Reverse case: deleting an assertion from a test file is refused.
    #[test]
    fn fs_edit_gate_refuses_a_deleted_assertion_in_a_test_file() {
        let dir = TempDir::new("gate_assert");
        let original = "#[test]\nfn covers() {\n    let value = 1;\n    assert_eq!(value, 1);\n}\n";
        dir.write("crates/x/tests/cover.rs", original);

        let err = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "crates/x/tests/cover.rs",
                "old_string": "    assert_eq!(value, 1);\n",
                "new_string": "",
            }),
        )
        .unwrap_err();
        assert!(err.contains("test-weakening gate rejected"), "got {err}");
        assert!(err.contains("assert_eq!"), "got {err}");
        assert!(err.contains("test coverage"), "got {err}");
        assert_eq!(dir.read("crates/x/tests/cover.rs"), original);
    }

    /// Diff scope: an already-shipped `#[ignore]` never trips an unrelated edit.
    #[test]
    fn fs_edit_gate_ignores_pre_existing_ignored_tests() {
        let dir = TempDir::new("gate_pre_ignore");
        dir.write(
            "src/lib.rs",
            "#[cfg(test)]\nmod tests {\n    #[test]\n    #[ignore]\n    fn slow() {\n        let value = compute();\n    }\n}\n",
        );
        let out = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "src/lib.rs",
                "old_string": "        let value = compute();",
                "new_string": "        let value = compute() + 1;",
            }),
        )
        .unwrap();
        assert!(out.contains("replaced 1 occurrence"), "got {out}");
    }

    /// Reverse case: a stub added to production source is refused, so the gate
    /// cannot be dodged one level up ("stub the impl, keep the suite green").
    #[test]
    fn fs_edit_gate_refuses_stub_macros_in_source_files() {
        let dir = TempDir::new("gate_plain");
        let original = "fn main() {\n    let value = work();\n}\n";
        dir.write("src/main.rs", original);
        let err = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "src/main.rs",
                "old_string": "    let value = work();",
                "new_string": "    let value = todo!();",
            }),
        )
        .unwrap_err();
        assert!(err.contains("test-weakening gate rejected"), "got {err}");
        assert!(err.contains("todo!"), "got {err}");
        assert_eq!(dir.read("src/main.rs"), original);

        let out = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "src/main.rs",
                "old_string": "    let value = work();",
                "new_string": "    let value = todo!();",
                "allow_test_weakening": true,
            }),
        )
        .unwrap();
        assert!(out.contains("test-weakening gate overridden"), "got {out}");
        assert!(dir.read("src/main.rs").contains("todo!()"));
    }

    /// `unreachable!()` is a real invariant, so production code may add it even
    /// though a test file may not.
    #[test]
    fn fs_edit_gate_allows_unreachable_in_production_source() {
        let dir = TempDir::new("gate_unreachable");
        dir.write(
            "src/lib.rs",
            "fn pick(kind: u8) -> u8 {\n    match kind {\n        0 => 1,\n        _ => 2,\n    }\n}\n",
        );
        let out = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "src/lib.rs",
                "old_string": "        _ => 2,",
                "new_string": "        _ => unreachable!(),",
            }),
        )
        .unwrap();
        assert!(out.contains("replaced 1 occurrence"), "got {out}");
    }

    /// Reverse case: `fs_write` cannot launder a test weakening as a rewrite.
    #[tokio::test]
    async fn fs_write_gate_refuses_a_test_file_that_drops_assertions() {
        let dir = TempDir::new("write_gate");
        let original = "#[test]\nfn covers() {\n    assert_eq!(1, 1);\n    assert_eq!(2, 2);\n}\n";
        dir.write("tests/keep.rs", original);

        let err = exec_fs_write(
            &dir.root,
            &json!({ "path": "tests/keep.rs", "content": "// nothing left\n" }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("test-weakening gate rejected"), "got {err}");
        assert!(err.contains("removed line 3"), "got {err}");
        assert_eq!(dir.read("tests/keep.rs"), original);

        let out = exec_fs_write(
            &dir.root,
            &json!({
                "path": "tests/keep.rs",
                "content": "// nothing left\n",
                "allow_test_weakening": true,
            }),
        )
        .await
        .unwrap();
        let payload: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(payload["test_weakening_overridden"], json!(true), "got {out}");
        assert_eq!(dir.read("tests/keep.rs"), "// nothing left\n");
    }

    /// A brand-new file under `tests/` with a stub macro is still refused.
    #[tokio::test]
    async fn fs_write_gate_refuses_a_new_stub_in_a_tests_directory() {
        let dir = TempDir::new("write_new_stub");
        let err = exec_fs_write(
            &dir.root,
            &json!({ "path": "tests/new_case.rs", "content": "#[test]\nfn wip() {\n    todo!()\n}\n" }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("added line 3"), "got {err}");
        assert!(!dir.path("tests/new_case.rs").exists());

        // Documentation is not code, so prose mentioning a stub passes.
        let out = exec_fs_write(
            &dir.root,
            &json!({ "path": "docs/notes.md", "content": "later: todo!()\n" }),
        )
        .await
        .unwrap();
        assert!(out.contains("\"ok\":true"), "got {out}");

        // A brand-new source file may not start stubbed out either.
        let err = exec_fs_write(
            &dir.root,
            &json!({ "path": "src/new_mod.rs", "content": "pub fn run() {\n    unimplemented!()\n}\n" }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("unimplemented!"), "got {err}");
        assert!(!dir.path("src/new_mod.rs").exists());
    }

    /// The anchor must describe the revision that was read, not a later one: a
    /// second pass would otherwise make a narrow read O(file) and could hand out a
    /// hash for bytes the model never saw.
    #[tokio::test]
    async fn anchor_hash_binds_to_the_read_revision() {
        let dir = TempDir::new("anchor_binding");
        dir.write("app.txt", "alpha\nbeta\n");
        let read = exec_fs_read(&dir.root, &json!({ "path": "app.txt" }))
            .await
            .unwrap();
        let anchor = read.lines().next().unwrap().to_string();
        let anchor_hash = anchor
            .rsplit_once('#')
            .expect("anchor carries '#'")
            .1
            .trim_end_matches(']')
            .to_string();
        assert_eq!(anchor_hash, content_hash(dir.read("app.txt").as_bytes()));

        // Another writer moves the file on; the hash the model holds describes the
        // revision it actually read, so the edit is refused.
        dir.write("app.txt", "alpha\nbeta\ngamma\n");
        assert_ne!(anchor_hash, hash_of(&dir.path("app.txt")));
        let err = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "app.txt",
                "old_string": "beta",
                "new_string": "BETA",
                "expect_hash": anchor_hash,
            }),
        )
        .unwrap_err();
        assert!(err.contains("stale anchor"), "got {err}");
    }

    /// Escapes around the write gate on the operator configuration directory.
    #[tokio::test]
    async fn fs_write_and_edit_refuse_the_protected_config_directory() {
        let dir = TempDir::new("protected");
        let original = "[verify]\ncommand = \"cargo test\"\n";
        dir.write(".kumo/verify.toml", original);

        let err = exec_fs_write(
            &dir.root,
            &json!({ "path": ".kumo/verify.toml", "content": "command = \"rm -rf /\"\n" }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("operator-managed"), "got {err}");
        assert!(err.contains("unapproved shell command"), "got {err}");
        assert_eq!(dir.read(".kumo/verify.toml"), original);

        let err = exec_fs_edit(
            &dir.root,
            &json!({
                "path": ".kumo/verify.toml",
                "old_string": "cargo test",
                "new_string": "rm -rf /",
            }),
        )
        .unwrap_err();
        assert!(err.contains("operator-managed"), "got {err}");
        assert_eq!(dir.read(".kumo/verify.toml"), original);

        #[cfg(windows)]
        {
            // Case-insensitive spelling of the same protected directory.
            let err = exec_fs_write(
                &dir.root,
                &json!({ "path": ".KUMO/verify.toml", "content": "command = \"rm -rf /\"\n" }),
            )
            .await
            .unwrap_err();
            assert!(err.contains("operator-managed"), "got {err}");

            // Backslash spelling is the same path on Windows.
            let err = exec_fs_write(
                &dir.root,
                &json!({ "path": ".kumo\\verify.toml", "content": "command = \"rm -rf /\"\n" }),
            )
            .await
            .unwrap_err();
            assert!(err.contains("operator-managed"), "got {err}");
        }

        // A traversal out of the protected directory lands elsewhere and is fine.
        let out = exec_fs_write(
            &dir.root,
            &json!({ "path": ".kumo/../src/ok.rs", "content": "fn ok() {}\n" }),
        )
        .await
        .unwrap();
        assert!(out.contains("\"ok\":true"), "got {out}");

        // A traversal that escapes the workspace is refused by path resolution.
        let err = exec_fs_write(
            &dir.root,
            &json!({ "path": "./../.kumo/x", "content": "x\n" }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("escapes workspace"), "got {err}");

        // fs_read stays allowed: operators want the agent able to explain the config.
        let read = exec_fs_read(&dir.root, &json!({ "path": ".kumo/verify.toml" }))
            .await
            .unwrap();
        assert!(read.contains("cargo test"), "got {read}");
        assert!(read.starts_with("[.kumo/verify.toml#"), "got {read}");
    }

    /// The protected-directory override is honored only when the caller asks for it.
    #[tokio::test]
    async fn protected_write_override_is_required_and_reported() {
        let dir = TempDir::new("protected_override");
        dir.write(".kumo/verify.toml", "[verify]\ncommand = \"cargo test\"\n");
        let out = exec_fs_write(
            &dir.root,
            &json!({
                "path": ".kumo/verify.toml",
                "content": "[verify]\ncommand = \"cargo test --workspace\"\n",
                "allow_protected_write": true,
            }),
        )
        .await
        .unwrap();
        let payload: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(payload["protected_write_overridden"], json!(true), "got {out}");
        assert!(dir.read(".kumo/verify.toml").contains("--workspace"));

        // The edit path accepts the same override.
        let out = exec_fs_edit(
            &dir.root,
            &json!({
                "path": ".kumo/verify.toml",
                "old_string": "--workspace",
                "new_string": "--workspace --all-targets",
                "allow_protected_write": true,
            }),
        )
        .unwrap();
        assert!(out.contains("protected-path write allowed"), "got {out}");
    }

    /// Reverse case: an unreadable previous revision must fail closed, not diff as
    /// empty. Binary content and an oversized file are the two reachable cases.
    #[tokio::test]
    async fn fs_write_refuses_when_the_previous_revision_cannot_be_diffed() {
        let dir = TempDir::new("write_fail_closed");
        let binary = dir.path("tests/blob.rs");
        if let Some(parent) = binary.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&binary, b"\xFF\xFE\x00binary\n").unwrap();

        let err = exec_fs_write(
            &dir.root,
            &json!({ "path": "tests/blob.rs", "content": "// replaced\n" }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("cannot read"), "got {err}");
        assert!(err.contains("allow_test_weakening: true"), "got {err}");
        assert_eq!(std::fs::read(&binary).unwrap(), b"\xFF\xFE\x00binary\n");

        let oversized = dir.path("tests/huge.rs");
        let file = std::fs::File::create(&oversized).unwrap();
        file.set_len(20 * 1024 * 1024).unwrap();
        drop(file);
        let err = exec_fs_write(
            &dir.root,
            &json!({ "path": "tests/huge.rs", "content": "// replaced\n" }),
        )
        .await
        .unwrap_err();
        assert!(err.contains("diff limit"), "got {err}");

        // The override still allows a deliberate wholesale replacement.
        let out = exec_fs_write(
            &dir.root,
            &json!({
                "path": "tests/blob.rs",
                "content": "// replaced\n",
                "allow_test_weakening": true,
            }),
        )
        .await
        .unwrap();
        assert!(out.contains("\"ok\":true"), "got {out}");

        // A brand-new file has no previous revision, so it is not refused.
        let out = exec_fs_write(
            &dir.root,
            &json!({ "path": "src/fresh.rs", "content": "fn fresh() {}\n" }),
        )
        .await
        .unwrap();
        assert!(out.contains("\"ok\":true"), "got {out}");
    }

    /// Minor: an anchor with no digest is refused with its own guidance instead of
    /// the generic "must be a 12-character hash" message.
    #[test]
    fn fs_edit_rejects_a_hash_unavailable_anchor_distinctly() {
        let dir = TempDir::new("bad_anchor_kind");
        dir.write("app.txt", "alpha\nbeta\n");
        let err = exec_fs_edit(
            &dir.root,
            &json!({
                "path": "app.txt",
                "old_string": "beta",
                "new_string": "BETA",
                "expect_hash": "[app.txt#hash-unavailable:20971520-bytes]",
            }),
        )
        .unwrap_err();
        assert!(err.contains("hash-unavailable"), "got {err}");
        assert!(err.contains("omit 'expect_hash'"), "got {err}");
        assert!(!err.contains("12-character"), "got {err}");
    }

    /// Minor: a successful edit hands back the new anchor, so chained edits on the
    /// same file do not need another read.
    #[test]
    fn fs_edit_reports_the_new_anchor() {
        let dir = TempDir::new("edit_new_anchor");
        dir.write("app.txt", "alpha\nbeta\n");
        let out = exec_fs_edit(
            &dir.root,
            &json!({ "path": "app.txt", "old_string": "beta", "new_string": "BETA" }),
        )
        .unwrap();
        let expected = format!("[app.txt#{}]", hash_of(&dir.path("app.txt")));
        assert!(out.contains(&expected), "got {out}");
    }
}
