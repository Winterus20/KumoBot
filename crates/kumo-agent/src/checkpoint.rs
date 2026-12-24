//! Per-turn checkpoint capture and conversation/workspace rewind.
//!
//! Each user turn owns a checkpoint row (`turn_checkpoints`, id == turn id).
//! The workspace and long-term memory id sets are snapshotted lazily before the
//! first tool call of a turn that can mutate state, so a turn that only reads
//! never pays for a copy. Rewinding a message truncates the conversation and,
//! in `Everything` mode, restores the workspace tree and memory sets from the
//! snapshot taken just before that message's turn ran.

use super::{AgentError, AgentLoop, AgentResult, TurnContext};
use kumo_proto::{MessageDto, MessageRole, RewindMode};
use kumo_store::{CheckpointRecord, RewindMessagesResult, StoreError};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

/// Directory names that are never copied into or deleted from a workspace
/// snapshot, wherever they appear in the tree.
const EXCLUDED_DIR_NAMES: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    "__pycache__",
    ".venv",
    "venv",
    ".kumo",
    ".kumo-data",
    "artifacts",
];

/// Upper bound on files captured in one workspace snapshot.
const MAX_SNAPSHOT_FILES: usize = 20_000;

/// Upper bound on total captured bytes in one workspace snapshot (512 MiB).
const MAX_SNAPSHOT_BYTES: u64 = 512 * 1024 * 1024;

/// Tools that only read state: dispatching them never needs a workspace
/// snapshot first.
const READ_ONLY_TOOLS: &[&str] = &[
    "fs_read",
    "fs_glob",
    "fs_grep",
    "recall_history",
    "bot_list",
    "switch_model",
    "bot_stop",
];

const TREE_DIR_NAME: &str = "tree";
const MEMORIES_FILE_NAME: &str = "memories.json";
const CHECKPOINT_ROOT_MISSING_NOTE: &str = "checkpoint root is not configured";
const NO_SNAPSHOT_WARNING: &str =
    "Çalışma alanı anlık görüntüsü bulunamadı; yalnızca konuşma geri alındı.";

/// Result of rewinding a bot conversation to a user message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewindOutcome {
    pub prompt: String,
    pub removed_messages: u32,
    pub restored_files: u32,
    pub deleted_files: u32,
    pub workspace_restored: bool,
    pub warning: Option<String>,
}

/// Read-only preview of what an `Everything` rewind would remove and restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewindPreview {
    pub removed_messages: u32,
    pub restored_files: Vec<String>,
    pub deleted_files: Vec<String>,
    pub workspace_restored: bool,
    pub warning: Option<String>,
}

/// Whether a tool call is safe to run without capturing a checkpoint first.
pub(crate) fn is_checkpoint_read_only_tool(name: &str) -> bool {
    READ_ONLY_TOOLS.contains(&name)
}

/// A snapshot attempt failure: either a cap was exceeded (recorded as
/// `skipped`) or an IO error occurred (recorded as `failed`).
#[derive(Debug)]
enum SnapshotFailure {
    CapExceeded(String),
    Io(String),
}

/// Result of the blocking half of an `Everything` restore.
struct RestoreBlocking {
    tree: Result<RestoreStats, String>,
    memories: Result<BTreeMap<String, Vec<String>>, String>,
}

#[derive(Default)]
struct RestoreStats {
    restored_files: u32,
    deleted_files: u32,
}

/// Read-only workspace diff used by [`AgentLoop::preview_rewind`].
#[derive(Default)]
struct WorkspaceDiff {
    restored_files: Vec<String>,
    deleted_files: Vec<String>,
}

struct TreeEntry {
    rel: String,
    abs: PathBuf,
}

#[derive(Default)]
struct TreeScan {
    files: Vec<TreeEntry>,
    dirs: Vec<String>,
}

impl AgentLoop {
    /// Configures the directory under which per-turn checkpoint snapshots live.
    pub fn set_checkpoint_root(&self, root: PathBuf) {
        if let Ok(mut guard) = self.inner.checkpoint_root.write() {
            *guard = Some(root);
        }
    }

    /// The configured checkpoint root, if any.
    pub fn checkpoint_root(&self) -> Option<PathBuf> {
        self.inner
            .checkpoint_root
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Captures the once-per-turn workspace and memory snapshot if it has not
    /// been attempted yet. Best effort: a failure is recorded on the checkpoint
    /// row and never blocks the tool call that triggered it.
    pub(crate) async fn ensure_checkpoint_snapshot(&self, ctx: &TurnContext) {
        let Some(root) = self.checkpoint_root() else {
            // No checkpoint root wired (unit tests): record the skip once.
            if let Ok(Some(record)) = self.inner.db.get_checkpoint(&ctx.turn_id).await {
                if record.status == "none" {
                    let _ = self
                        .inner
                        .db
                        .set_checkpoint_snapshot(
                            &ctx.turn_id,
                            "skipped",
                            None,
                            Some(CHECKPOINT_ROOT_MISSING_NOTE),
                        )
                        .await;
                }
            }
            return;
        };

        // Serialize capture: two mutating tool calls of one turn must not race
        // on the same snapshot directory.
        let _snapshot_guard = self.inner.checkpoint_snapshot_lock.lock().await;
        let Ok(Some(record)) = self.inner.db.get_checkpoint(&ctx.turn_id).await else {
            return;
        };
        if record.status != "none" {
            return;
        }

        let memories = match self.inner.db.all_memory_ids_by_bot().await {
            Ok(memories) => memories,
            Err(err) => {
                let note = format!("memory snapshot failed: {err}");
                let _ = self
                    .inner
                    .db
                    .set_checkpoint_snapshot(&ctx.turn_id, "failed", None, Some(&note))
                    .await;
                return;
            }
        };

        let turn_id = ctx.turn_id.clone();
        let workspace_root = self.inner.workspace_root.clone();
        let task_turn_id = turn_id.clone();
        let blocking = tokio::task::spawn_blocking(move || {
            snapshot_turn(&root, &task_turn_id, &workspace_root, &memories)
        })
        .await;

        match blocking {
            Ok(Ok(())) => {
                let _ = self
                    .inner
                    .db
                    .set_checkpoint_snapshot(&turn_id, "ready", Some(&turn_id), None)
                    .await;
            }
            Ok(Err(SnapshotFailure::CapExceeded(note))) => {
                let _ = self
                    .inner
                    .db
                    .set_checkpoint_snapshot(&turn_id, "skipped", None, Some(&note))
                    .await;
            }
            Ok(Err(SnapshotFailure::Io(note))) => {
                let _ = self
                    .inner
                    .db
                    .set_checkpoint_snapshot(&turn_id, "failed", None, Some(&note))
                    .await;
            }
            Err(join) => {
                let note = format!("snapshot task failed: {join}");
                let _ = self
                    .inner
                    .db
                    .set_checkpoint_snapshot(&turn_id, "failed", None, Some(&note))
                    .await;
            }
        }
    }

    /// Rewinds `bot_id`'s conversation to (and including) the user message
    /// `message_id`. `Conversation` only truncates messages and removes their
    /// attachments/checkpoints; `Everything` also restores the workspace tree
    /// and long-term memory sets from the pre-turn snapshot when one exists.
    pub async fn rewind_to_message(
        &self,
        bot_id: &str,
        message_id: &str,
        mode: RewindMode,
    ) -> AgentResult<RewindOutcome> {
        if self.is_turn_active(bot_id) {
            return Err(AgentError::TurnActive(bot_id.to_string()));
        }

        match mode {
            RewindMode::Conversation => {
                let result = self.inner.db.rewind_messages(bot_id, message_id).await?;
                self.cleanup_rewound_files(&result).await;
                Ok(RewindOutcome {
                    prompt: result.prompt,
                    removed_messages: result.removed_messages,
                    restored_files: 0,
                    deleted_files: 0,
                    workspace_restored: false,
                    warning: None,
                })
            }
            RewindMode::Everything => {
                // Validate the target before touching the workspace: the snapshot
                // choice needs the message's `created_at` and role.
                let target = self.validate_rewind_target(bot_id, message_id).await?;

                let checkpoint_root = self.checkpoint_root();
                let snapshot = self
                    .usable_snapshot_dir(bot_id, message_id, &target.created_at)
                    .await?;

                let mut restored_files = 0u32;
                let mut deleted_files = 0u32;
                let mut workspace_restored = false;
                let mut warning: Option<String> = None;

                match (checkpoint_root.as_deref(), snapshot) {
                    (Some(root), Some(snapshot_dir)) => {
                        let workspace = self.inner.workspace_root.clone();
                        let root_for_scan = root.to_path_buf();
                        let dir_for_task = snapshot_dir;
                        let blocking = tokio::task::spawn_blocking(move || RestoreBlocking {
                            tree: restore_workspace_tree(
                                &workspace,
                                &dir_for_task,
                                Some(root_for_scan.as_path()),
                            )
                            .map_err(|err| format!("Çalışma alanı geri yüklenemedi: {err}")),
                            memories: read_memories_json(&dir_for_task).map_err(|err| {
                                format!("Bellek anlık görüntüsü okunamadı: {err}")
                            }),
                        })
                        .await;

                        match blocking {
                            Ok(RestoreBlocking {
                                tree: Ok(stats),
                                memories,
                            }) => {
                                restored_files = stats.restored_files;
                                deleted_files = stats.deleted_files;
                                workspace_restored = true;
                                match memories {
                                    Ok(memories) => {
                                        for (memory_bot, keep_ids) in &memories {
                                            if let Err(err) = self
                                                .inner
                                                .db
                                                .prune_memories_except(memory_bot, keep_ids)
                                                .await
                                            {
                                                warning = Some(format!(
                                                    "Bellekler geri yüklenemedi: {err}"
                                                ));
                                                break;
                                            }
                                        }
                                    }
                                    Err(note) => warning = Some(note),
                                }
                            }
                            Ok(RestoreBlocking {
                                tree: Err(note),
                                memories,
                            }) => {
                                warning = Some(match memories {
                                    Err(memory_note) => format!("{note}; {memory_note}"),
                                    Ok(_) => note,
                                });
                            }
                            Err(join) => {
                                warning = Some(format!(
                                    "Çalışma alanı geri yüklenemedi (görev hatası): {join}"
                                ));
                            }
                        }
                    }
                    _ => {
                        warning = Some(NO_SNAPSHOT_WARNING.to_string());
                    }
                }

                let result = self.inner.db.rewind_messages(bot_id, message_id).await?;
                self.cleanup_rewound_files(&result).await;
                self.clear_bot_route(bot_id);
                if let Ok(mut guard) = self.inner.system_updates.lock() {
                    guard.remove(bot_id);
                }
                let _ = self.invalidate_external_session(bot_id).await;

                Ok(RewindOutcome {
                    prompt: result.prompt,
                    removed_messages: result.removed_messages,
                    restored_files,
                    deleted_files,
                    workspace_restored,
                    warning,
                })
            }
        }
    }

    /// Computes what an `Everything` rewind to `message_id` would remove and
    /// restore, without modifying the conversation, workspace, snapshot or any
    /// checkpoint row.
    pub async fn preview_rewind(
        &self,
        bot_id: &str,
        message_id: &str,
    ) -> AgentResult<RewindPreview> {
        if self.is_turn_active(bot_id) {
            return Err(AgentError::TurnActive(bot_id.to_string()));
        }

        let target = self.validate_rewind_target(bot_id, message_id).await?;

        let messages = self.inner.db.list_messages(bot_id).await?;
        let Some(position) = messages.iter().position(|message| message.id == message_id) else {
            return Err(StoreError::Validation(format!(
                "message '{message_id}' not found for bot '{bot_id}'"
            ))
            .into());
        };
        let removed_messages = u32::try_from(messages.len() - position).unwrap_or(u32::MAX);

        let checkpoint_root = self.checkpoint_root();
        let snapshot = self
            .usable_snapshot_dir(bot_id, message_id, &target.created_at)
            .await?;

        match (checkpoint_root.as_deref(), snapshot) {
            (Some(root), Some(snapshot_dir)) => {
                let workspace = self.inner.workspace_root.clone();
                let root_for_scan = root.to_path_buf();
                let blocking = tokio::task::spawn_blocking(move || {
                    diff_workspace_tree(
                        &workspace,
                        &snapshot_dir,
                        Some(root_for_scan.as_path()),
                    )
                })
                .await;
                match blocking {
                    Ok(Ok(diff)) => Ok(RewindPreview {
                        removed_messages,
                        restored_files: diff.restored_files,
                        deleted_files: diff.deleted_files,
                        workspace_restored: true,
                        warning: None,
                    }),
                    Ok(Err(err)) => Ok(RewindPreview {
                        removed_messages,
                        restored_files: Vec::new(),
                        deleted_files: Vec::new(),
                        workspace_restored: false,
                        warning: Some(format!("Çalışma alanı farkı hesaplanamadı: {err}")),
                    }),
                    Err(join) => Ok(RewindPreview {
                        removed_messages,
                        restored_files: Vec::new(),
                        deleted_files: Vec::new(),
                        workspace_restored: false,
                        warning: Some(format!(
                            "Çalışma alanı farkı hesaplanamadı (görev hatası): {join}"
                        )),
                    }),
                }
            }
            _ => Ok(RewindPreview {
                removed_messages,
                restored_files: Vec::new(),
                deleted_files: Vec::new(),
                workspace_restored: false,
                warning: Some(NO_SNAPSHOT_WARNING.to_string()),
            }),
        }
    }

    /// Loads `message_id` and verifies it is a user message of `bot_id`. The
    /// validation strings match the store's `rewind_messages` contract: missing
    /// or foreign messages contain "not found", non-user messages contain
    /// "not a user message".
    async fn validate_rewind_target(
        &self,
        bot_id: &str,
        message_id: &str,
    ) -> AgentResult<MessageDto> {
        let target = self
            .inner
            .db
            .get_message(message_id)
            .await?
            .ok_or_else(|| {
                StoreError::Validation(format!(
                    "message '{message_id}' not found for bot '{bot_id}'"
                ))
            })?;
        if target.bot_id != bot_id {
            return Err(StoreError::Validation(format!(
                "message '{message_id}' not found for bot '{bot_id}'"
            ))
            .into());
        }
        if target.role != MessageRole::User {
            return Err(StoreError::Validation(format!(
                "message '{message_id}' is not a user message; only user messages can be rewound"
            ))
            .into());
        }
        Ok(target)
    }

    /// Deletes every checkpoint row of `bot_id` and removes its snapshot
    /// directories, returning how many rows were removed.
    pub async fn purge_checkpoints_for_bot(&self, bot_id: &str) -> AgentResult<u32> {
        let removed = self.inner.db.delete_checkpoints_for_bot(bot_id).await?;
        let removed_count = removed.len() as u32;
        let Some(root) = self.checkpoint_root() else {
            return Ok(removed_count);
        };
        let snapshot_dirs: Vec<String> = removed
            .iter()
            .filter_map(|checkpoint| checkpoint.snapshot_dir.clone())
            .collect();
        if !snapshot_dirs.is_empty() {
            let _ = tokio::task::spawn_blocking(move || {
                for snapshot_dir in &snapshot_dirs {
                    remove_checkpoint_dir(&root, snapshot_dir);
                }
            })
            .await;
        }
        Ok(removed_count)
    }

    /// Picks the snapshot directory to restore for an `Everything` rewind: the
    /// target message's own ready checkpoint when its directory exists, else
    /// the earliest ready checkpoint created at or after the target message.
    async fn usable_snapshot_dir(
        &self,
        bot_id: &str,
        message_id: &str,
        target_created_at: &str,
    ) -> AgentResult<Option<PathBuf>> {
        let Some(root) = self.checkpoint_root() else {
            return Ok(None);
        };
        let target_checkpoint = self
            .inner
            .db
            .get_checkpoint_for_message(bot_id, message_id)
            .await?;
        if let Some(dir) = ready_snapshot_dir(&root, target_checkpoint.as_ref()) {
            return Ok(Some(dir));
        }
        let fallback = self
            .inner
            .db
            .earliest_ready_checkpoint_at_or_after(target_created_at)
            .await?;
        Ok(ready_snapshot_dir(&root, fallback.as_ref()))
    }

    /// Removes attachment files and checkpoint snapshot directories named by
    /// a completed conversation truncation. All errors are deliberately ignored
    /// (cleanup must never fail the rewind itself).
    async fn cleanup_rewound_files(&self, result: &RewindMessagesResult) {
        let workspace_root = self.inner.workspace_root.clone();
        let checkpoint_root = self.checkpoint_root();
        let attachments = result.attachment_rel_paths.clone();
        let snapshot_dirs: Vec<String> = result
            .removed_checkpoints
            .iter()
            .filter_map(|checkpoint| checkpoint.snapshot_dir.clone())
            .collect();
        if attachments.is_empty() && (checkpoint_root.is_none() || snapshot_dirs.is_empty()) {
            return;
        }
        let _ = tokio::task::spawn_blocking(move || {
            for rel_path in &attachments {
                remove_attachment_file(&workspace_root, rel_path);
            }
            if let Some(root) = checkpoint_root.as_deref() {
                for snapshot_dir in &snapshot_dirs {
                    remove_checkpoint_dir(root, snapshot_dir);
                }
            }
        })
        .await;
    }
}

/// Returns the ready snapshot directory of `record` when the snapshot status is
/// `ready`, the directory name is safe, and the directory exists.
fn ready_snapshot_dir(root: &Path, record: Option<&CheckpointRecord>) -> Option<PathBuf> {
    let record = record?;
    if record.status != "ready" {
        return None;
    }
    let snapshot_dir = record.snapshot_dir.as_deref()?;
    let dir = checked_snapshot_dir(root, snapshot_dir)?;
    if dir.is_dir() {
        Some(dir)
    } else {
        None
    }
}

/// A snapshot directory name must be a single normal path component: no empty
/// name, no `.`/`..`, no separators, no drive prefix or stream colon.
fn is_safe_snapshot_component(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') || name.contains(':') {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

/// Joins `snapshot_dir` under `root` only when it is a safe single component
/// and the result is a direct child of `root`.
fn checked_snapshot_dir(root: &Path, snapshot_dir: &str) -> Option<PathBuf> {
    if !is_safe_snapshot_component(snapshot_dir) {
        return None;
    }
    let dir = root.join(snapshot_dir);
    if dir.parent() != Some(root) {
        return None;
    }
    Some(dir)
}

/// Removes `<root>/<snapshot_dir>` after validating the name; invalid names are
/// ignored so a corrupted row can never delete anything outside the root.
fn remove_checkpoint_dir(root: &Path, snapshot_dir: &str) {
    if let Some(dir) = checked_snapshot_dir(root, snapshot_dir) {
        let _ = fs::remove_dir_all(dir);
    }
}

/// Removes an attachment file under the workspace root; relative paths that
/// escape the workspace are ignored.
fn remove_attachment_file(workspace_root: &Path, rel_path: &str) {
    let rel = Path::new(rel_path);
    if rel.as_os_str().is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return;
    }
    let _ = fs::remove_file(workspace_root.join(rel));
}

/// Normalizes a relative path for checkpoint-root skip comparison. Windows
/// compares paths case-insensitively; other platforms keep exact casing.
#[cfg(windows)]
fn normalize_rel_path(rel: &str) -> String {
    rel.replace('\\', "/").to_lowercase()
}

/// Normalizes a relative path for checkpoint-root skip comparison on
/// case-sensitive platforms.
#[cfg(not(windows))]
fn normalize_rel_path(rel: &str) -> String {
    rel.replace('\\', "/")
}

/// The checkpoint root's path relative to `src_root` when nested under it.
/// `Some("")` means the checkpoint root *is* the workspace root.
fn checkpoint_skip_rel(checkpoint_root: &Path, src_root: &Path) -> Option<String> {
    let skip = fs::canonicalize(checkpoint_root).ok()?;
    let src = fs::canonicalize(src_root).ok()?;
    let rel = skip.strip_prefix(&src).ok()?;
    Some(normalize_rel_path(&rel.to_string_lossy()))
}

/// Returns true for symlinks and, on Windows, any reparse point (including
/// junctions), so the walker never follows a link out of the tree.
fn is_link_or_reparse(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Captures one turn's snapshot directory: `<root>/<turn_id>/tree/**` plus
/// `<root>/<turn_id>/memories.json`. On any failure the partial directory is
/// removed before returning.
fn snapshot_turn(
    checkpoint_root: &Path,
    turn_id: &str,
    workspace_root: &Path,
    memories: &BTreeMap<String, Vec<String>>,
) -> Result<(), SnapshotFailure> {
    if !is_safe_snapshot_component(turn_id) {
        return Err(SnapshotFailure::Io(
            "turn id is not a valid snapshot directory name".to_string(),
        ));
    }
    let dir = checkpoint_root.join(turn_id);
    let result = write_snapshot(&dir, checkpoint_root, workspace_root, memories);
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

fn write_snapshot(
    dir: &Path,
    checkpoint_root: &Path,
    workspace_root: &Path,
    memories: &BTreeMap<String, Vec<String>>,
) -> Result<(), SnapshotFailure> {
    let tree = dir.join(TREE_DIR_NAME);
    fs::create_dir_all(&tree).map_err(|err| {
        SnapshotFailure::Io(format!("failed to create snapshot directory: {err}"))
    })?;
    copy_workspace_tree(workspace_root, &tree, checkpoint_root)?;
    write_memories_json(dir, memories)
        .map_err(|err| SnapshotFailure::Io(format!("failed to write memories snapshot: {err}")))?;
    Ok(())
}

/// Copies the trackable workspace files into `dst_root`, enforcing the
/// exclusion list, link skipping, and the file/size caps.
fn copy_workspace_tree(
    src_root: &Path,
    dst_root: &Path,
    checkpoint_root: &Path,
) -> Result<(), SnapshotFailure> {
    let skip = checkpoint_skip_rel(checkpoint_root, src_root);
    if skip.as_deref() == Some("") {
        // The snapshot would land inside its own source; refuse instead of
        // recursing into the snapshot directory.
        return Err(SnapshotFailure::Io(
            "checkpoint root must not be the workspace root".to_string(),
        ));
    }

    let mut stack: Vec<(PathBuf, PathBuf, String)> =
        vec![(src_root.to_path_buf(), dst_root.to_path_buf(), String::new())];
    let mut files = 0usize;
    let mut bytes = 0u64;

    while let Some((src_dir, dst_dir, rel_prefix)) = stack.pop() {
        let entries = match fs::read_dir(&src_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => {
                return Err(SnapshotFailure::Io(format!(
                    "failed to read workspace directory '{}': {err}",
                    src_dir.display()
                )));
            }
        };
        for entry in entries {
            let entry = entry.map_err(|err| {
                SnapshotFailure::Io(format!("failed to read workspace entry: {err}"))
            })?;
            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                continue;
            };
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(meta) => meta,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => {
                    return Err(SnapshotFailure::Io(format!(
                        "failed to inspect '{}': {err}",
                        entry.path().display()
                    )));
                }
            };
            if is_link_or_reparse(&meta) {
                continue;
            }
            let rel = if rel_prefix.is_empty() {
                name.to_string()
            } else {
                format!("{rel_prefix}/{name}")
            };
            if meta.is_dir() {
                if EXCLUDED_DIR_NAMES.contains(&name) {
                    continue;
                }
                if skip
                    .as_deref()
                    .is_some_and(|skipped| skipped == normalize_rel_path(&rel).as_str())
                {
                    continue;
                }
                let next_dst = dst_dir.join(name);
                fs::create_dir_all(&next_dst).map_err(|err| {
                    SnapshotFailure::Io(format!(
                        "failed to create snapshot directory '{}': {err}",
                        next_dst.display()
                    ))
                })?;
                stack.push((entry.path(), next_dst, rel));
            } else if meta.is_file() {
                files += 1;
                if files > MAX_SNAPSHOT_FILES {
                    return Err(SnapshotFailure::CapExceeded(format!(
                        "workspace snapshot skipped: more than {MAX_SNAPSHOT_FILES} files"
                    )));
                }
                bytes = bytes.saturating_add(meta.len());
                if bytes > MAX_SNAPSHOT_BYTES {
                    return Err(SnapshotFailure::CapExceeded(format!(
                        "workspace snapshot skipped: total size exceeds {} MiB",
                        MAX_SNAPSHOT_BYTES / (1024 * 1024)
                    )));
                }
                let dst = dst_dir.join(name);
                fs::copy(entry.path(), &dst).map_err(|err| {
                    SnapshotFailure::Io(format!(
                        "failed to copy '{}' into the snapshot: {err}",
                        entry.path().display()
                    ))
                })?;
            }
        }
    }
    Ok(())
}

/// Walks a tree collecting regular files and directories, skipping excluded
/// directory names, links/reparse points, and (when given) the checkpoint root
/// nested under `root`.
fn scan_tree(root: &Path, checkpoint_root: Option<&Path>) -> io::Result<TreeScan> {
    let mut scan = TreeScan::default();
    let skip = checkpoint_root.and_then(|cp| checkpoint_skip_rel(cp, root));
    if skip.as_deref() == Some("") {
        // `root` is the checkpoint root itself: nothing in it is tracked state.
        return Ok(scan);
    }
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound && !prefix.is_empty() => continue,
            Err(err) => return Err(err),
        };
        for entry in entries {
            let entry = entry?;
            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                continue;
            };
            let meta = match fs::symlink_metadata(entry.path()) {
                Ok(meta) => meta,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(err),
            };
            if is_link_or_reparse(&meta) {
                continue;
            }
            let rel = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            };
            if meta.is_dir() {
                if EXCLUDED_DIR_NAMES.contains(&name) {
                    continue;
                }
                if skip
                    .as_deref()
                    .is_some_and(|skipped| skipped == normalize_rel_path(&rel).as_str())
                {
                    continue;
                }
                scan.dirs.push(rel.clone());
                stack.push((entry.path(), rel));
            } else if meta.is_file() {
                scan.files.push(TreeEntry {
                    rel,
                    abs: entry.path(),
                });
            }
        }
    }
    Ok(scan)
}

/// Restores `workspace_root` to the state captured in `<snapshot_dir>/tree`:
/// deletes tracked files absent from the snapshot, creates missing directories
/// and copies every snapshot file over the current one. Excluded directories
/// and links are never touched on either side.
fn restore_workspace_tree(
    workspace_root: &Path,
    snapshot_dir: &Path,
    checkpoint_root: Option<&Path>,
) -> io::Result<RestoreStats> {
    let snapshot = scan_tree(&snapshot_dir.join(TREE_DIR_NAME), None)?;
    let current = match scan_tree(workspace_root, checkpoint_root) {
        Ok(scan) => scan,
        Err(err) if err.kind() == io::ErrorKind::NotFound => TreeScan::default(),
        Err(err) => return Err(err),
    };
    let snapshot_files: HashSet<&str> = snapshot
        .files
        .iter()
        .map(|file| file.rel.as_str())
        .collect();
    let current_files: HashMap<&str, &PathBuf> = current
        .files
        .iter()
        .map(|file| (file.rel.as_str(), &file.abs))
        .collect();

    let mut deleted_files = 0u32;
    for file in &current.files {
        if snapshot_files.contains(file.rel.as_str()) {
            continue;
        }
        match fs::remove_file(&file.abs) {
            Ok(()) => deleted_files += 1,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }

    fs::create_dir_all(workspace_root)?;
    for dir in &snapshot.dirs {
        fs::create_dir_all(workspace_root.join(dir))?;
    }
    let mut restored_files = 0u32;
    for file in &snapshot.files {
        // Only files that actually differ from the snapshot are rewritten and
        // counted: the count then matches the preview's "Geri getirilecek
        // dosyalar" list instead of counting untouched copies.
        if let Some(current_abs) = current_files.get(file.rel.as_str()) {
            if !files_differ(&file.abs, current_abs)? {
                continue;
            }
        }
        let dst = workspace_root.join(&file.rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&file.abs, &dst)?;
        restored_files += 1;
    }
    Ok(RestoreStats {
        restored_files,
        deleted_files,
    })
}

/// Read-only diff between the current tracked workspace tree and a snapshot
/// tree: snapshot files that are missing or differ now are "restored"; current
/// files absent from the snapshot are "deleted". Paths use forward slashes and
/// both lists are sorted. Nothing is written on either side.
fn diff_workspace_tree(
    workspace_root: &Path,
    snapshot_dir: &Path,
    checkpoint_root: Option<&Path>,
) -> io::Result<WorkspaceDiff> {
    let snapshot = scan_tree(&snapshot_dir.join(TREE_DIR_NAME), None)?;
    let current = match scan_tree(workspace_root, checkpoint_root) {
        Ok(scan) => scan,
        Err(err) if err.kind() == io::ErrorKind::NotFound => TreeScan::default(),
        Err(err) => return Err(err),
    };
    let current_files: BTreeMap<&str, &Path> = current
        .files
        .iter()
        .map(|file| (file.rel.as_str(), file.abs.as_path()))
        .collect();
    let snapshot_files: HashSet<&str> = snapshot
        .files
        .iter()
        .map(|file| file.rel.as_str())
        .collect();

    let mut restored_files = Vec::new();
    for file in &snapshot.files {
        let restored = match current_files.get(file.rel.as_str()) {
            None => true,
            Some(current_path) => files_differ(&file.abs, current_path)?,
        };
        if restored {
            restored_files.push(file.rel.clone());
        }
    }
    let mut deleted_files: Vec<String> = current
        .files
        .iter()
        .filter(|file| !snapshot_files.contains(file.rel.as_str()))
        .map(|file| file.rel.clone())
        .collect();
    restored_files.sort();
    deleted_files.sort();
    Ok(WorkspaceDiff {
        restored_files,
        deleted_files,
    })
}

/// Byte comparison of two files: length mismatch is an immediate difference,
/// otherwise both files are compared in fixed-size fully filled chunks.
fn files_differ(left: &Path, right: &Path) -> io::Result<bool> {
    if fs::metadata(left)?.len() != fs::metadata(right)?.len() {
        return Ok(true);
    }
    let mut left_file = fs::File::open(left)?;
    let mut right_file = fs::File::open(right)?;
    let mut left_buf = [0u8; 8192];
    let mut right_buf = [0u8; 8192];
    loop {
        let left_read = read_full(&mut left_file, &mut left_buf)?;
        let right_read = read_full(&mut right_file, &mut right_buf)?;
        if left_read != right_read || left_buf[..left_read] != right_buf[..right_read] {
            return Ok(true);
        }
        if left_read == 0 {
            return Ok(false);
        }
    }
}

/// Fills `buf` from `file` until it is full or EOF, returning the bytes read.
fn read_full(file: &mut fs::File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        let read = file.read(&mut buf[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    Ok(filled)
}

fn write_memories_json(dir: &Path, memories: &BTreeMap<String, Vec<String>>) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(memories)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    fs::write(dir.join(MEMORIES_FILE_NAME), bytes)
}

fn read_memories_json(dir: &Path) -> io::Result<BTreeMap<String, Vec<String>>> {
    let bytes = fs::read(dir.join(MEMORIES_FILE_NAME))?;
    serde_json::from_slice(&bytes).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::AgentTestEnv;
    use crate::{AgentConfig, AgentError};
    use kumo_store::{NewAttachment, NewCheckpoint, NewMessage};
    use std::collections::BTreeMap;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "kumo_checkpoint_{label}_{}",
                uuid::Uuid::new_v4().simple()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(path, content).expect("write test file");
    }

    #[test]
    fn snapshot_excludes_noise_dirs_and_nested_checkpoint_root() {
        let temp = TempDir::new("snapshot_copy");
        let workspace = temp.path.join("workspace");
        let checkpoint_root = workspace.join("checkpoints");
        write_file(&workspace.join("src/main.rs"), "fn main() {}");
        write_file(&workspace.join("notes.txt"), "v1");
        write_file(&workspace.join("docs/guide.md"), "guide");
        write_file(&workspace.join(".git/config"), "git");
        write_file(&workspace.join("node_modules/pkg/index.js"), "pkg");
        write_file(&workspace.join("target/debug/out"), "bin");
        write_file(&workspace.join("dist/app.js"), "dist");
        write_file(&workspace.join("build/out.o"), "build");
        write_file(&workspace.join(".next/cache"), "next");
        write_file(&workspace.join(".nuxt/cache"), "nuxt");
        write_file(&workspace.join("__pycache__/a.pyc"), "pyc");
        write_file(&workspace.join(".venv/bin/python"), "venv");
        write_file(&workspace.join("venv/bin/python"), "venv2");
        write_file(&workspace.join(".kumo/approvals.json"), "{}");
        write_file(&workspace.join(".kumo-data/db"), "db");
        write_file(&workspace.join("artifacts/uploads/a/file.txt"), "up");

        let mut memories = BTreeMap::new();
        memories.insert(
            "bot_1".to_string(),
            vec!["mem_a".to_string(), "mem_b".to_string()],
        );

        snapshot_turn(&checkpoint_root, "turn_1", &workspace, &memories).expect("snapshot");

        let snapshot_dir = checkpoint_root.join("turn_1");
        let tree = snapshot_dir.join("tree");
        assert!(tree.join("src/main.rs").is_file());
        assert!(tree.join("notes.txt").is_file());
        assert!(tree.join("docs/guide.md").is_file());
        for excluded in [
            ".git",
            "node_modules",
            "target",
            "dist",
            "build",
            ".next",
            ".nuxt",
            "__pycache__",
            ".venv",
            "venv",
            ".kumo",
            ".kumo-data",
            "artifacts",
            "checkpoints",
        ] {
            assert!(
                !tree.join(excluded).exists(),
                "excluded dir '{excluded}' must not be copied"
            );
        }
        assert_eq!(
            read_memories_json(&snapshot_dir).expect("read memories"),
            memories
        );
    }

    #[test]
    fn restore_roundtrip_adds_modifies_deletes_and_leaves_excluded_dirs() {
        let temp = TempDir::new("restore_roundtrip");
        let workspace = temp.path.join("workspace");
        let checkpoint_root = temp.path.join("checkpoints");
        write_file(&workspace.join("src/main.rs"), "fn main() { /* v1 */ }");
        write_file(&workspace.join("notes.txt"), "v1");
        write_file(&workspace.join("docs/guide.md"), "guide");
        write_file(&workspace.join("node_modules/pkg/index.js"), "pkg");
        write_file(&workspace.join(".git/HEAD"), "ref");

        let memories = BTreeMap::new();
        snapshot_turn(&checkpoint_root, "turn_1", &workspace, &memories).expect("snapshot");
        let snapshot_dir = checkpoint_root.join("turn_1");

        // Mutate after the snapshot: modify, remove a dir, add a file, touch excluded dirs.
        fs::write(workspace.join("notes.txt"), "v2").expect("modify notes");
        fs::remove_dir_all(workspace.join("docs")).expect("remove docs dir");
        fs::remove_file(workspace.join("src/main.rs")).expect("remove main");
        write_file(&workspace.join("new.txt"), "new");
        write_file(&workspace.join("node_modules/pkg/added.js"), "added");
        write_file(&workspace.join(".git/HEAD"), "changed");

        let stats =
            restore_workspace_tree(&workspace, &snapshot_dir, Some(checkpoint_root.as_path()))
                .expect("restore");
        assert_eq!(
            stats.restored_files, 3,
            "src/main.rs, notes.txt and docs/guide.md are written"
        );
        assert_eq!(stats.deleted_files, 1, "new.txt is deleted");
        assert_eq!(
            fs::read_to_string(workspace.join("notes.txt")).expect("read notes"),
            "v1"
        );
        assert_eq!(
            fs::read_to_string(workspace.join("src/main.rs")).expect("read main"),
            "fn main() { /* v1 */ }"
        );
        assert_eq!(
            fs::read_to_string(workspace.join("docs/guide.md")).expect("read guide"),
            "guide"
        );
        assert!(!workspace.join("new.txt").exists());
        assert!(workspace.join("node_modules/pkg/added.js").is_file());
        assert_eq!(
            fs::read_to_string(workspace.join(".git/HEAD")).expect("read head"),
            "changed"
        );
        assert!(snapshot_dir.join("tree/notes.txt").is_file());
    }

    #[test]
    fn snapshot_dir_names_are_validated_before_joining() {
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "C:",
            "turn:stream",
            "../escape",
        ] {
            assert!(!is_safe_snapshot_component(bad), "must reject {bad:?}");
            assert!(checked_snapshot_dir(Path::new("root"), bad).is_none());
        }
        assert!(is_safe_snapshot_component("turn_abc123"));
        let root = Path::new("checkpoints");
        assert_eq!(
            checked_snapshot_dir(root, "turn_abc123"),
            Some(root.join("turn_abc123"))
        );
    }

    #[test]
    fn snapshot_rejects_checkpoint_root_equal_to_workspace_and_cleans_up() {
        let temp = TempDir::new("root_equals_workspace");
        let workspace = temp.path.join("workspace");
        write_file(&workspace.join("a.txt"), "a");
        let result = snapshot_turn(&workspace, "turn_x", &workspace, &BTreeMap::new());
        assert!(matches!(result, Err(SnapshotFailure::Io(_))));
        assert!(!workspace.join("turn_x").exists());
        assert_eq!(
            fs::read_to_string(workspace.join("a.txt")).expect("read a"),
            "a"
        );
    }

    #[tokio::test]
    async fn rewind_conversation_truncates_and_removes_attachment_and_checkpoint_dir() {
        let env = AgentTestEnv::new("rewind_conv", AgentConfig::default()).await;
        let checkpoint_root = env.dir.join("checkpoints");
        env.agent.set_checkpoint_root(checkpoint_root.clone());
        assert_eq!(env.agent.checkpoint_root(), Some(checkpoint_root.clone()));

        let msg1 = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "first".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("msg1");
        // Checkpoint for the first turn is created before the second user message
        // exists, exactly like `prepare_turn` does.
        env.db
            .create_checkpoint(NewCheckpoint {
                id: "turn_a".into(),
                bot_id: env.bot_id.clone(),
                user_message_id: msg1.id.clone(),
            })
            .await
            .expect("checkpoint a");
        let dir_a = checkpoint_root.join("turn_a");
        fs::create_dir_all(dir_a.join("tree")).expect("dir a");
        env.db
            .set_checkpoint_snapshot("turn_a", "ready", Some("turn_a"), None)
            .await
            .expect("ready a");

        let msg2 = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "second".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("msg2");
        let _reply = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: "answer".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("reply");
        env.db
            .create_checkpoint(NewCheckpoint {
                id: "turn_b".into(),
                bot_id: env.bot_id.clone(),
                user_message_id: msg2.id.clone(),
            })
            .await
            .expect("checkpoint b");
        let dir_b = checkpoint_root.join("turn_b");
        fs::create_dir_all(dir_b.join("tree")).expect("dir b");
        env.db
            .set_checkpoint_snapshot("turn_b", "ready", Some("turn_b"), None)
            .await
            .expect("ready b");

        let rel_path = "artifacts/uploads/u1/second.txt";
        let attachment = env
            .db
            .create_attachment(NewAttachment {
                id: None,
                filename: "second.txt".into(),
                rel_path: rel_path.into(),
                content_type: None,
                size_bytes: 3,
            })
            .await
            .expect("attachment");
        env.db
            .bind_attachments(std::slice::from_ref(&attachment.id), &env.bot_id, &msg2.id)
            .await
            .expect("bind attachment");
        let attachment_path = env.workspace.join(rel_path);
        write_file(&attachment_path, "abc");
        write_file(&env.workspace.join("keep.txt"), "keep");

        let outcome = env
            .agent
            .rewind_to_message(&env.bot_id, &msg2.id, RewindMode::Conversation)
            .await
            .expect("rewind");
        assert_eq!(outcome.prompt, "second");
        assert_eq!(outcome.removed_messages, 2);
        assert_eq!(outcome.restored_files, 0);
        assert_eq!(outcome.deleted_files, 0);
        assert!(!outcome.workspace_restored);
        assert!(outcome.warning.is_none());

        let remaining = env.db.list_messages(&env.bot_id).await.expect("messages");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, msg1.id);
        assert!(!attachment_path.exists(), "attachment file removed");
        assert!(!dir_b.exists(), "removed checkpoint dir cleaned up");
        assert!(dir_a.exists(), "kept checkpoint dir stays");
        assert_eq!(
            fs::read_to_string(env.workspace.join("keep.txt")).expect("read keep"),
            "keep"
        );
    }

    #[tokio::test]
    async fn rewind_refuses_active_turn_and_everything_without_snapshot_warns() {
        let env = AgentTestEnv::new("rewind_none", AgentConfig::default()).await;
        let msg = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "first".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("msg");
        let reply = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: "answer".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("reply");

        let token = crate::CancelToken::default();
        env.agent
            .inner
            .active_cancels
            .lock()
            .expect("lock active cancels")
            .insert(env.bot_id.clone(), ("turn_live".into(), token));
        let refused = env
            .agent
            .rewind_to_message(&env.bot_id, &msg.id, RewindMode::Everything)
            .await
            .expect_err("active turn must refuse");
        assert!(
            matches!(&refused, AgentError::TurnActive(id) if id == &env.bot_id),
            "unexpected error: {refused:?}"
        );
        assert_eq!(
            refused.to_string(),
            format!(
                "bot '{}' has a running turn; stop it before rewinding",
                env.bot_id
            )
        );
        env.agent
            .inner
            .active_cancels
            .lock()
            .expect("lock active cancels")
            .remove(&env.bot_id);

        // Non-user targets are rejected before anything is truncated.
        let invalid = env
            .agent
            .rewind_to_message(&env.bot_id, &reply.id, RewindMode::Everything)
            .await
            .expect_err("assistant target must be rejected");
        match invalid {
            AgentError::Store(kumo_store::StoreError::Validation(message)) => {
                assert!(message.contains("not a user message"), "{message}");
            }
            other => panic!("expected validation error, got {other:?}"),
        }
        assert_eq!(
            env.db.list_messages(&env.bot_id).await.expect("messages").len(),
            2,
            "rejected rewind leaves messages intact"
        );

        // No checkpoint root / no snapshot: conversation truncates with the exact warning.
        let outcome = env
            .agent
            .rewind_to_message(&env.bot_id, &msg.id, RewindMode::Everything)
            .await
            .expect("rewind");
        assert_eq!(outcome.prompt, "first");
        assert_eq!(outcome.removed_messages, 2);
        assert_eq!(outcome.restored_files, 0);
        assert_eq!(outcome.deleted_files, 0);
        assert!(!outcome.workspace_restored);
        assert_eq!(
            outcome.warning.as_deref(),
            Some("Çalışma alanı anlık görüntüsü bulunamadı; yalnızca konuşma geri alındı.")
        );
        assert!(env
            .db
            .list_messages(&env.bot_id)
            .await
            .expect("messages")
            .is_empty());
    }

    #[tokio::test]
    async fn rewind_everything_restores_workspace_and_clears_updates() {
        let env = AgentTestEnv::new("rewind_restore", AgentConfig::default()).await;
        let checkpoint_root = env.dir.join("checkpoints");
        env.agent.set_checkpoint_root(checkpoint_root.clone());

        write_file(&env.workspace.join("notes.txt"), "v1");
        write_file(&env.workspace.join("src/lib.rs"), "before");
        snapshot_turn(
            &checkpoint_root,
            "turn_ready",
            &env.workspace,
            &BTreeMap::new(),
        )
        .expect("snapshot");

        let msg = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "go".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("msg");
        env.db
            .create_checkpoint(NewCheckpoint {
                id: "turn_ready".into(),
                bot_id: env.bot_id.clone(),
                user_message_id: msg.id.clone(),
            })
            .await
            .expect("checkpoint");
        env.db
            .set_checkpoint_snapshot("turn_ready", "ready", Some("turn_ready"), None)
            .await
            .expect("ready");

        // The turn mutates the workspace and queues a system update.
        write_file(&env.workspace.join("notes.txt"), "v2");
        write_file(&env.workspace.join("extra.txt"), "extra");
        env.agent
            .push_system_update(&env.bot_id, "<system-update/>");

        let outcome = env
            .agent
            .rewind_to_message(&env.bot_id, &msg.id, RewindMode::Everything)
            .await
            .expect("rewind");
        assert!(
            outcome.workspace_restored,
            "restore failed: {:?}",
            outcome.warning
        );
        assert!(outcome.warning.is_none(), "warning: {:?}", outcome.warning);
        assert_eq!(outcome.prompt, "go");
        assert_eq!(outcome.removed_messages, 1);
        // Only notes.txt changed; src/lib.rs already matches the snapshot.
        assert_eq!(outcome.restored_files, 1);
        assert_eq!(outcome.deleted_files, 1);
        assert_eq!(
            fs::read_to_string(env.workspace.join("notes.txt")).expect("notes"),
            "v1"
        );
        assert_eq!(
            fs::read_to_string(env.workspace.join("src/lib.rs")).expect("lib"),
            "before"
        );
        assert!(!env.workspace.join("extra.txt").exists());
        assert!(
            !checkpoint_root.join("turn_ready").exists(),
            "removed checkpoint dir cleaned up"
        );
        assert!(
            env.agent.drain_system_updates(&env.bot_id).is_empty(),
            "queued system updates cleared"
        );
        assert!(env
            .db
            .list_messages(&env.bot_id)
            .await
            .expect("messages")
            .is_empty());
    }

    #[test]
    fn preview_diff_reports_modified_created_deleted_and_skips_noise() {
        let temp = TempDir::new("preview_diff");
        let workspace = temp.path.join("workspace");
        let checkpoint_root = temp.path.join("checkpoints");
        write_file(&workspace.join("same.txt"), "same");
        write_file(&workspace.join("changed.txt"), "old");
        write_file(&workspace.join("gone.txt"), "gone");
        write_file(&workspace.join("nested/dir/a.txt"), "a");
        snapshot_turn(&checkpoint_root, "turn_1", &workspace, &BTreeMap::new()).expect("snapshot");
        let snapshot_dir = checkpoint_root.join("turn_1");

        // Mutate the workspace after the snapshot.
        fs::write(workspace.join("changed.txt"), "new").expect("modify changed");
        fs::remove_file(workspace.join("gone.txt")).expect("remove gone");
        write_file(&workspace.join("added.txt"), "added");
        write_file(&workspace.join("nested/new.txt"), "new");
        write_file(&workspace.join("node_modules/pkg/added.js"), "noise");
        write_file(&workspace.join("target/debug/out"), "noise");
        write_file(&workspace.join(".git/HEAD"), "noise");

        let diff = diff_workspace_tree(&workspace, &snapshot_dir, Some(checkpoint_root.as_path()))
            .expect("diff");
        assert_eq!(diff.restored_files, vec!["changed.txt", "gone.txt"]);
        assert_eq!(diff.deleted_files, vec!["added.txt", "nested/new.txt"]);

        // Read-only: neither the workspace nor the snapshot was modified.
        assert_eq!(
            fs::read_to_string(workspace.join("changed.txt")).expect("changed"),
            "new"
        );
        assert!(!workspace.join("gone.txt").exists());
        assert!(workspace.join("added.txt").exists());
        assert_eq!(
            fs::read_to_string(snapshot_dir.join("tree/changed.txt")).expect("snapshot changed"),
            "old"
        );
        assert!(snapshot_dir.join("tree/gone.txt").is_file());
    }

    #[test]
    fn preview_diff_skips_excluded_dirs_and_nested_checkpoint_root() {
        let temp = TempDir::new("preview_diff_nested");
        let workspace = temp.path.join("workspace");
        let checkpoint_root = workspace.join("checkpoints");
        write_file(&workspace.join("tracked.txt"), "v1");
        snapshot_turn(&checkpoint_root, "turn_1", &workspace, &BTreeMap::new()).expect("snapshot");
        let snapshot_dir = checkpoint_root.join("turn_1");

        // Noise created after the snapshot must not show up as deleted files.
        write_file(&workspace.join("target/debug/out"), "noise");
        write_file(&workspace.join("artifacts/uploads/x/f.txt"), "noise");
        write_file(&workspace.join("node_modules/a.js"), "noise");
        write_file(&workspace.join("checkpoints/stray.txt"), "noise");

        let diff = diff_workspace_tree(&workspace, &snapshot_dir, Some(checkpoint_root.as_path()))
            .expect("diff");
        assert!(diff.restored_files.is_empty(), "{:?}", diff.restored_files);
        assert!(diff.deleted_files.is_empty(), "{:?}", diff.deleted_files);
    }

    #[tokio::test]
    async fn preview_rewind_reports_pending_changes_without_modifying_anything() {
        let env = AgentTestEnv::new("preview_rewind", AgentConfig::default()).await;
        let checkpoint_root = env.dir.join("checkpoints");
        env.agent.set_checkpoint_root(checkpoint_root.clone());

        let earlier = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "earlier".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("earlier");
        write_file(&env.workspace.join("notes.txt"), "v1");
        write_file(&env.workspace.join("src/lib.rs"), "before");
        snapshot_turn(
            &checkpoint_root,
            "turn_ready",
            &env.workspace,
            &BTreeMap::new(),
        )
        .expect("snapshot");

        let msg = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "go".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("msg");
        let reply = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: "answer".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("reply");
        env.db
            .create_checkpoint(NewCheckpoint {
                id: "turn_ready".into(),
                bot_id: env.bot_id.clone(),
                user_message_id: msg.id.clone(),
            })
            .await
            .expect("checkpoint");
        env.db
            .set_checkpoint_snapshot("turn_ready", "ready", Some("turn_ready"), None)
            .await
            .expect("ready");

        // The turn mutates the workspace after its snapshot.
        write_file(&env.workspace.join("notes.txt"), "v2");
        fs::remove_file(env.workspace.join("src/lib.rs")).expect("remove lib");
        write_file(&env.workspace.join("extra.txt"), "extra");

        let preview = env
            .agent
            .preview_rewind(&env.bot_id, &msg.id)
            .await
            .expect("preview");
        assert_eq!(preview.removed_messages, 2, "msg + assistant reply");
        assert_eq!(preview.restored_files, vec!["notes.txt", "src/lib.rs"]);
        assert_eq!(preview.deleted_files, vec!["extra.txt"]);
        assert!(preview.workspace_restored);
        assert!(preview.warning.is_none());

        // Nothing was modified: workspace, snapshot, messages and checkpoint row stay.
        assert_eq!(
            fs::read_to_string(env.workspace.join("notes.txt")).expect("notes"),
            "v2"
        );
        assert!(!env.workspace.join("src/lib.rs").exists());
        assert!(env.workspace.join("extra.txt").exists());
        assert!(checkpoint_root.join("turn_ready/tree/notes.txt").is_file());
        let messages = env.db.list_messages(&env.bot_id).await.expect("messages");
        assert_eq!(messages.len(), 3, "earlier + msg + reply remain");
        assert_eq!(messages[0].id, earlier.id);
        assert_eq!(messages[1].id, msg.id);
        assert_eq!(messages[2].id, reply.id);
        let checkpoint = env
            .db
            .get_checkpoint("turn_ready")
            .await
            .expect("checkpoint query")
            .expect("checkpoint row");
        assert_eq!(checkpoint.status, "ready");
        assert_eq!(checkpoint.snapshot_dir.as_deref(), Some("turn_ready"));
    }

    #[tokio::test]
    async fn preview_rewind_without_snapshot_warns_and_rejects_bad_targets() {
        let env = AgentTestEnv::new("preview_rewind_none", AgentConfig::default()).await;
        let msg = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::User,
                content_text: "first".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("msg");
        let reply = env
            .db
            .append_message(NewMessage {
                id: None,
                bot_id: env.bot_id.clone(),
                role: MessageRole::Assistant,
                content_text: "answer".into(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                token_count: 1,
                raw_artifact_path: None,
            })
            .await
            .expect("reply");

        let token = crate::CancelToken::default();
        env.agent
            .inner
            .active_cancels
            .lock()
            .expect("lock active cancels")
            .insert(env.bot_id.clone(), ("turn_live".into(), token));
        let refused = env
            .agent
            .preview_rewind(&env.bot_id, &msg.id)
            .await
            .expect_err("active turn must refuse");
        assert!(
            matches!(&refused, AgentError::TurnActive(id) if id == &env.bot_id),
            "unexpected error: {refused:?}"
        );
        env.agent
            .inner
            .active_cancels
            .lock()
            .expect("lock active cancels")
            .remove(&env.bot_id);

        let invalid = env
            .agent
            .preview_rewind(&env.bot_id, &reply.id)
            .await
            .expect_err("assistant target must be rejected");
        match invalid {
            AgentError::Store(kumo_store::StoreError::Validation(message)) => {
                assert!(message.contains("not a user message"), "{message}");
            }
            other => panic!("expected validation error, got {other:?}"),
        }
        let missing = env
            .agent
            .preview_rewind(&env.bot_id, "msg_missing")
            .await
            .expect_err("missing target must be rejected");
        match missing {
            AgentError::Store(kumo_store::StoreError::Validation(message)) => {
                assert!(message.contains("not found"), "{message}");
            }
            other => panic!("expected validation error, got {other:?}"),
        }

        let preview = env
            .agent
            .preview_rewind(&env.bot_id, &msg.id)
            .await
            .expect("preview");
        assert_eq!(preview.removed_messages, 2);
        assert!(preview.restored_files.is_empty());
        assert!(preview.deleted_files.is_empty());
        assert!(!preview.workspace_restored);
        assert_eq!(
            preview.warning.as_deref(),
            Some("Çalışma alanı anlık görüntüsü bulunamadı; yalnızca konuşma geri alındı.")
        );
        let messages = env.db.list_messages(&env.bot_id).await.expect("messages");
        assert_eq!(messages.len(), 2, "preview removes nothing");
    }
}
