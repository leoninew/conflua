use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use serde_json::json;

use crate::dto::{WorkspaceGitInProgressOp, WorkspaceGitPullMode, WorkspaceGitWriteResult};
use crate::errors::WorkspaceFilesError;
use crate::local_git::{
    parse_porcelain_v2_z, parse_worktree_list_porcelain, GitOutput, LocalWorkspaceGitReader,
};
use crate::local_git_history::validate_git_ref_name;
use crate::models::WorkspaceRoot;
use crate::path_policy::{
    normalize_relative_path, resolve_sandboxed_path, DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS,
    DEFAULT_GIT_REMOTE_TIMEOUT_SECONDS, MAX_GIT_OUTPUT_BYTES,
};
use crate::worktree::normalize_workspace_identity;

const MAX_LOCK_ENTRIES: usize = 512;
pub const MAX_GIT_WRITE_PATHS: usize = 500;
pub const MAX_GIT_COMMIT_MESSAGE_LEN: usize = 16_384;

#[derive(Debug, Default)]
struct BinaryLockState {
    locked: bool,
}

#[derive(Debug, Default)]
struct KeyLock {
    state: Mutex<BinaryLockState>,
    cond: Condvar,
}

impl KeyLock {
    fn lock(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while guard.locked {
            guard = self.cond.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
        guard.locked = true;
    }

    fn unlock(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.locked = false;
        self.cond.notify_one();
    }
}

/// Owned RAII guard holding sorted per-root and common-gitdir write locks.
pub struct WorkspaceGitWriteGuard {
    locks: Vec<Arc<KeyLock>>,
}

impl Drop for WorkspaceGitWriteGuard {
    fn drop(&mut self) {
        for lock in self.locks.iter().rev() {
            lock.unlock();
        }
    }
}

/// Process-wide serial write lock table keyed by normalized workspace root and common gitdir.
#[derive(Debug, Default)]
pub struct WorkspaceGitWriteLock {
    table: Mutex<HashMap<String, Arc<KeyLock>>>,
}

impl WorkspaceGitWriteLock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<WorkspaceGitWriteLock> = OnceLock::new();
        GLOBAL.get_or_init(WorkspaceGitWriteLock::default)
    }

    pub fn acquire(
        &self,
        root_path: &str,
        common_git_dir: Option<&Path>,
    ) -> WorkspaceGitWriteGuard {
        let mut keys = Vec::with_capacity(2);
        let root_identity = canonical_lock_identity(Path::new(root_path));
        keys.push(format!("root:{root_identity}"));
        if let Some(common_dir) = common_git_dir {
            let common_identity = canonical_lock_identity(common_dir);
            keys.push(format!("common:{common_identity}"));
        }
        keys.sort();
        keys.dedup();

        let acquired_arcs = {
            let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
            if table.len() >= MAX_LOCK_ENTRIES {
                table.retain(|_, lock| Arc::strong_count(lock) > 1);
            }
            keys.into_iter()
                .map(|key| {
                    let entry = table
                        .entry(key)
                        .or_insert_with(|| Arc::new(KeyLock::default()));
                    Arc::clone(entry)
                })
                .collect::<Vec<_>>()
        };

        for lock in &acquired_arcs {
            lock.lock();
        }
        WorkspaceGitWriteGuard {
            locks: acquired_arcs,
        }
    }
}

fn canonical_lock_identity(path: &Path) -> String {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    normalize_workspace_identity(&resolved.to_string_lossy())
}

/// Strip ANSI escape sequences (CSI/OSC/ESC) and truncate UTF-8 safely to `max_bytes`.
pub fn sanitize_git_output(raw: &[u8], max_bytes: usize) -> String {
    let text = String::from_utf8_lossy(raw);
    let mut cleaned = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                b'[' => {
                    // CSI: ESC [ params intermediates final(@..~)
                    i += 1;
                    while i < bytes.len() {
                        let b = bytes[i];
                        i += 1;
                        if (0x40..=0x7e).contains(&b) {
                            break;
                        }
                    }
                }
                b']' => {
                    // OSC: ESC ] ... (BEL or ESC \)
                    i += 1;
                    while i < bytes.len() {
                        let b = bytes[i];
                        i += 1;
                        if b == 0x07 {
                            break;
                        }
                        if b == 0x1b && i < bytes.len() && bytes[i] == b'\\' {
                            i += 1;
                            break;
                        }
                    }
                }
                _ => {
                    i += 1;
                }
            }
            continue;
        }
        // Advance one valid UTF-8 scalar from `text`.
        let rest = &text[i..];
        let Some(ch) = rest.chars().next() else {
            break;
        };
        if ch == '\r' {
            if rest.as_bytes().get(1) == Some(&b'\n') {
                cleaned.push('\n');
                i += 2;
                continue;
            }
            cleaned.push('\n');
            i += 1;
            continue;
        }
        cleaned.push(ch);
        i += ch.len_utf8();
    }

    let trimmed = cleaned.trim();
    if trimmed.len() <= max_bytes {
        return trimmed.to_string();
    }
    let mut end = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    trimmed[..end].trim_end().to_string()
}

fn combine_git_output(out: &GitOutput) -> String {
    let mut buf = Vec::with_capacity(out.stdout.len() + out.stderr.len() + 1);
    let stdout_trim = out.stdout.trim_ascii();
    let stderr_trim = out.stderr.trim_ascii();
    if !stdout_trim.is_empty() {
        buf.extend_from_slice(stdout_trim);
    }
    if !stderr_trim.is_empty() {
        if !buf.is_empty() {
            buf.push(b'\n');
        }
        buf.extend_from_slice(stderr_trim);
    }
    sanitize_git_output(&buf, MAX_GIT_OUTPUT_BYTES)
}

fn extract_git_error_output(out: &GitOutput) -> String {
    let stderr_clean = sanitize_git_output(&out.stderr, MAX_GIT_OUTPUT_BYTES);
    if !stderr_clean.is_empty() {
        return stderr_clean;
    }
    sanitize_git_output(&out.stdout, MAX_GIT_OUTPUT_BYTES)
}

fn is_non_fast_forward_pull_error(lower: &str) -> bool {
    lower.contains("not possible to fast-forward")
        || lower.contains("divergent branches")
        || lower.contains("how to reconcile divergent branches")
        || lower.contains("non-fast-forward")
}

fn is_non_fast_forward_push_error(lower: &str) -> bool {
    lower.contains("non-fast-forward")
        || lower.contains("[rejected]")
        || lower.contains("fetch first")
        || lower.contains("tip of your current branch is behind")
        || lower.contains("updates were rejected")
}

fn is_conflict_error(lower: &str) -> bool {
    lower.contains("conflict")
        || lower.contains("unmerged files")
        || lower.contains("fix conflicts")
        || lower.contains("automatic merge failed")
}

fn is_nothing_to_commit_error(lower: &str) -> bool {
    lower.contains("nothing to commit")
        || lower.contains("no changes added to commit")
        || lower.contains("nothing added to commit")
}

fn is_dirty_worktree_error(lower: &str) -> bool {
    lower.contains("would be overwritten by checkout")
        || lower.contains("would be overwritten by merge")
        || lower.contains("would be overwritten by cherry-pick")
        || lower.contains("commit your changes or stash them")
        || lower.contains("untracked working tree files would be overwritten")
        || lower.contains("your local changes to the following files would be overwritten")
}

fn is_unmerged_branch_error(lower: &str) -> bool {
    lower.contains("is not fully merged") || lower.contains("not fully merged")
}

fn is_branch_checked_out_error(lower: &str) -> bool {
    (lower.contains("cannot delete branch") && lower.contains("used by worktree"))
        || lower.contains("checked out at")
}

fn is_hex_commit_sha(raw: &str) -> bool {
    (4..=40).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn validate_short_branch_name(raw: &str) -> Result<String, WorkspaceFilesError> {
    let valid = validate_git_ref_name(raw)?;
    if valid == "HEAD" || valid.starts_with("refs/") {
        return Err(WorkspaceFilesError::invalid_git_ref(
            "Invalid Git branch name",
        ));
    }
    Ok(valid)
}

enum CheckoutTarget {
    Local(String),
    Remote {
        remote_ref: String,
        local_name: String,
    },
}

fn validate_write_paths(paths: &[String]) -> Result<Vec<String>, WorkspaceFilesError> {
    if paths.is_empty() || paths.len() > MAX_GIT_WRITE_PATHS {
        return Err(WorkspaceFilesError::validation_error("Validation error"));
    }
    let mut normalized = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in paths {
        let rel = normalize_relative_path(raw, false)?;
        if seen.insert(rel.clone()) {
            normalized.push(rel);
        }
    }
    Ok(normalized)
}

/// Resolve a normalized relative path without dereferencing a leaf symlink.
/// Only parent segments are canonicalized and sandbox-checked against `root_path` and `.git`.
fn resolve_nofollow_sandbox_path(
    root_path: &str,
    rel_path: &str,
) -> Result<(String, PathBuf), WorkspaceFilesError> {
    let normalized = normalize_relative_path(rel_path, false)?;
    let (parent_rel, leaf) = match normalized.rsplit_once('/') {
        Some((parent, name)) => (parent, name),
        None => ("", normalized.as_str()),
    };
    let (_root_resolved, parent_resolved, _parent_norm) =
        resolve_sandboxed_path(root_path, parent_rel, true, true)?;
    let target = parent_resolved.join(leaf);
    Ok((normalized, target))
}

fn remove_untracked_sandbox_target(target: &Path) -> Result<(), WorkspaceFilesError> {
    let meta = match fs::symlink_metadata(target) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(WorkspaceFilesError::permission_denied(
                "Path permission denied",
            ));
        }
        Err(_) => {
            return Err(WorkspaceFilesError::io_error("Path cannot be accessed"));
        }
    };
    let is_symlink = meta.file_type().is_symlink();
    #[cfg(windows)]
    let is_link_like = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        is_symlink || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    };
    #[cfg(not(windows))]
    let is_link_like = is_symlink;
    let res = if meta.is_dir() && !is_link_like {
        fs::remove_dir(target)
    } else {
        match fs::remove_file(target) {
            Err(_) if is_link_like && cfg!(windows) => {
                // Windows directory symlinks and junctions require remove_dir instead of remove_file.
                fs::remove_dir(target)
            }
            other => other,
        }
    };
    res.map_err(|err| {
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            WorkspaceFilesError::permission_denied("Path permission denied")
        } else {
            WorkspaceFilesError::git_command_failed("Failed to discard untracked file")
        }
    })
}

fn error_details(git_stderr: &str, conflicted_files: Option<&[String]>) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    if !git_stderr.is_empty() {
        map.insert("gitStderr".to_string(), json!(git_stderr));
    }
    if let Some(files) = conflicted_files {
        if !files.is_empty() {
            map.insert("conflictedFiles".to_string(), json!(files));
        }
    }
    serde_json::Value::Object(map)
}

#[derive(Debug, Clone)]
struct BranchSyncSnapshot {
    head_branch: Option<String>,
    head_sha: Option<String>,
    upstream: Option<String>,
    ahead: usize,
    behind: usize,
    in_progress_op: Option<WorkspaceGitInProgressOp>,
    conflicted_files: Vec<String>,
}

impl LocalWorkspaceGitReader {
    pub(crate) fn acquire_write_lock(
        &self,
        root_path: &str,
    ) -> Result<WorkspaceGitWriteGuard, WorkspaceFilesError> {
        let common_dir = self.resolve_git_common_dir(root_path).ok();
        Ok(WorkspaceGitWriteLock::global().acquire(root_path, common_dir.as_deref()))
    }

    fn read_branch_sync_snapshot(
        &self,
        root_path: &str,
    ) -> Result<BranchSyncSnapshot, WorkspaceFilesError> {
        let in_progress_op = self.detect_in_progress_op(root_path)?;
        let status_out = self.run_git(
            root_path,
            &[
                "-c",
                "core.quotepath=false",
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "-uno",
            ],
        )?;
        if status_out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git branch status",
            ));
        }
        let parsed = parse_porcelain_v2_z(&status_out.stdout);
        let mut conflicted_files: Vec<String> = parsed
            .entries
            .into_values()
            .filter(|entry| entry.conflicted)
            .map(|entry| entry.path)
            .collect();
        conflicted_files.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
        Ok(BranchSyncSnapshot {
            head_branch: parsed.branch,
            head_sha: parsed.head_sha,
            upstream: parsed.upstream,
            ahead: parsed.ahead,
            behind: parsed.behind,
            in_progress_op,
            conflicted_files,
        })
    }

    fn list_remotes(&self, root_path: &str) -> Result<Vec<String>, WorkspaceFilesError> {
        let out = self.run_git(root_path, &["remote"])?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to list Git remotes",
            ));
        }
        let mut remotes: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        remotes.sort();
        remotes.dedup();
        Ok(remotes)
    }

    fn build_write_result(
        &self,
        root: &WorkspaceRoot,
        operation: &str,
        summary: String,
        output: String,
        snapshot: BranchSyncSnapshot,
    ) -> WorkspaceGitWriteResult {
        WorkspaceGitWriteResult {
            root_id: root.root_id.clone(),
            operation: operation.to_string(),
            summary,
            output,
            head_branch: snapshot.head_branch,
            head_sha: snapshot.head_sha,
            upstream: snapshot.upstream,
            ahead: snapshot.ahead,
            behind: snapshot.behind,
            in_progress_op: snapshot.in_progress_op,
            conflicted_files: snapshot.conflicted_files,
        }
    }

    pub fn git_fetch(
        &self,
        root: &WorkspaceRoot,
        remote: Option<&str>,
        prune: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let validated_remote = match remote {
            Some(raw) if !raw.is_empty() => Some(validate_git_ref_name(raw)?),
            _ => None,
        };
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let mut args: Vec<&str> = vec!["-c", "core.quotepath=false", "fetch"];
        if prune {
            args.push("--prune");
        }
        if let Some(ref remote_name) = validated_remote {
            args.push("--");
            args.push(remote_name.as_str());
        } else {
            args.push("--all");
        }

        let timeout = Duration::from_secs_f64(DEFAULT_GIT_REMOTE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(&root.path, &args, timeout, None, false)?;
        if out.status_code != Some(0) {
            let err_out = extract_git_error_output(&out);
            let mut err = WorkspaceFilesError::git_command_failed("Git fetch failed");
            if !err_out.is_empty() {
                err = err.with_details(error_details(&err_out, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = match validated_remote {
            Some(name) => format!("Fetched {name}"),
            None => "Fetched all remotes".to_string(),
        };
        Ok(self.build_write_result(root, "fetch", summary, output, snapshot))
    }

    pub fn git_pull(
        &self,
        root: &WorkspaceRoot,
        mode: WorkspaceGitPullMode,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let before = self.read_branch_sync_snapshot(&root.path)?;
        if before.in_progress_op.is_some() || !before.conflicted_files.is_empty() {
            let mut err = WorkspaceFilesError::git_conflict(
                "Repository has unresolved conflicts or an operation in progress",
            );
            if !before.conflicted_files.is_empty() {
                err = err.with_details(error_details("", Some(&before.conflicted_files)));
            }
            return Err(err);
        }
        if before.head_branch.is_none() {
            return Err(WorkspaceFilesError::git_detached_head(
                "Cannot pull on a detached HEAD",
            ));
        }
        if before.upstream.is_none() {
            return Err(WorkspaceFilesError::git_no_upstream(
                "Current branch has no upstream tracking branch",
            ));
        }

        let args: Vec<&str> = match mode {
            WorkspaceGitPullMode::FfOnly => {
                vec!["-c", "core.quotepath=false", "pull", "--ff-only"]
            }
            WorkspaceGitPullMode::Merge => {
                vec![
                    "-c",
                    "core.quotepath=false",
                    "pull",
                    "--no-rebase",
                    "--no-edit",
                ]
            }
        };

        let timeout = Duration::from_secs_f64(DEFAULT_GIT_REMOTE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(&root.path, &args, timeout, None, false)?;
        if out.status_code != Some(0) {
            let after = self.read_branch_sync_snapshot(&root.path).ok();
            let combined = combine_git_output(&out);
            let stderr_text = if !out.stderr.trim_ascii().is_empty() {
                sanitize_git_output(&out.stderr, MAX_GIT_OUTPUT_BYTES)
            } else {
                combined.clone()
            };
            let lower = combined.to_ascii_lowercase();
            let conflicted_files = after
                .as_ref()
                .map(|s| s.conflicted_files.clone())
                .unwrap_or_default();
            let has_op = after.as_ref().is_some_and(|s| s.in_progress_op.is_some());

            if !conflicted_files.is_empty() || has_op || is_conflict_error(&lower) {
                let mut err = WorkspaceFilesError::git_conflict("Git pull resulted in conflicts");
                let details = error_details(&stderr_text, Some(&conflicted_files));
                if details.as_object().is_some_and(|m| !m.is_empty()) {
                    err = err.with_details(details);
                }
                return Err(err);
            }
            if is_dirty_worktree_error(&lower) {
                let mut err = WorkspaceFilesError::git_dirty_worktree(
                    "Local uncommitted changes would be overwritten by pull",
                );
                if !stderr_text.is_empty() {
                    err = err.with_details(error_details(&stderr_text, None));
                }
                return Err(err);
            }
            if is_non_fast_forward_pull_error(&lower) {
                let mut err = WorkspaceFilesError::git_non_fast_forward(
                    "Branch has diverged and cannot be fast-forwarded",
                );
                if !stderr_text.is_empty() {
                    err = err.with_details(error_details(&stderr_text, None));
                }
                return Err(err);
            }
            let mut err = WorkspaceFilesError::git_command_failed("Git pull failed");
            if !stderr_text.is_empty() {
                err = err.with_details(error_details(&stderr_text, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = match mode {
            WorkspaceGitPullMode::FfOnly => "Pulled (fast-forward only)".to_string(),
            WorkspaceGitPullMode::Merge => "Pulled (merge)".to_string(),
        };
        Ok(self.build_write_result(root, "pull", summary, output, snapshot))
    }

    pub fn git_push(
        &self,
        root: &WorkspaceRoot,
        remote: Option<&str>,
        set_upstream: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let validated_remote = match remote {
            Some(raw) if !raw.is_empty() => Some(validate_git_ref_name(raw)?),
            _ => None,
        };
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let before = self.read_branch_sync_snapshot(&root.path)?;
        let Some(ref branch_name) = before.head_branch else {
            return Err(WorkspaceFilesError::git_detached_head(
                "Cannot push on a detached HEAD",
            ));
        };
        if before.head_sha.is_none() {
            return Err(WorkspaceFilesError::git_command_failed(
                "Cannot push before the first commit",
            ));
        }

        let mut owned_args: Vec<String> = vec!["-c".into(), "core.quotepath=false".into()];
        let summary = if before.upstream.is_none() {
            if !set_upstream {
                return Err(WorkspaceFilesError::git_no_upstream(
                    "Current branch has no upstream tracking branch",
                ));
            }
            let target_remote = if let Some(explicit) = validated_remote {
                explicit
            } else {
                let remotes = self.list_remotes(&root.path)?;
                if remotes.iter().any(|r| r == "origin") {
                    "origin".to_string()
                } else if remotes.len() == 1 {
                    remotes[0].clone()
                } else {
                    return Err(WorkspaceFilesError::git_remote_required(
                        "Remote name is required to set upstream",
                    ));
                }
            };
            owned_args.push("push".into());
            owned_args.push("-u".into());
            owned_args.push("--".into());
            owned_args.push(target_remote.clone());
            owned_args.push(branch_name.clone());
            format!("Pushed {branch_name} to {target_remote} and set upstream")
        } else if let Some(explicit) = validated_remote {
            owned_args.push("push".into());
            if set_upstream {
                owned_args.push("-u".into());
            }
            owned_args.push("--".into());
            owned_args.push(explicit.clone());
            owned_args.push(branch_name.clone());
            format!("Pushed {branch_name} to {explicit}")
        } else {
            owned_args.push("push".into());
            format!("Pushed {branch_name}")
        };

        let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        let timeout = Duration::from_secs_f64(DEFAULT_GIT_REMOTE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(&root.path, &arg_refs, timeout, None, false)?;
        if out.status_code != Some(0) {
            let combined = combine_git_output(&out);
            let stderr_text = if !out.stderr.trim_ascii().is_empty() {
                sanitize_git_output(&out.stderr, MAX_GIT_OUTPUT_BYTES)
            } else {
                combined.clone()
            };
            let lower = combined.to_ascii_lowercase();
            if is_non_fast_forward_push_error(&lower) {
                let mut err = WorkspaceFilesError::git_non_fast_forward(
                    "Remote rejected non-fast-forward push",
                );
                if !stderr_text.is_empty() {
                    err = err.with_details(error_details(&stderr_text, None));
                }
                return Err(err);
            }
            let mut err = WorkspaceFilesError::git_command_failed("Git push failed");
            if !stderr_text.is_empty() {
                err = err.with_details(error_details(&stderr_text, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        Ok(self.build_write_result(root, "push", summary, output, snapshot))
    }

    pub fn git_stage(
        &self,
        root: &WorkspaceRoot,
        paths: &[String],
        all: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let validated_paths = if all {
            if !paths.is_empty() {
                validate_write_paths(paths)?;
            }
            Vec::new()
        } else {
            validate_write_paths(paths)?
        };
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let mut args: Vec<&str> = vec![
            "--literal-pathspecs",
            "-c",
            "core.quotepath=false",
            "add",
            "-A",
        ];
        if !all {
            args.push("--");
            for path in &validated_paths {
                args.push(path.as_str());
            }
        }
        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(&root.path, &args, timeout, None, false)?;
        if out.status_code != Some(0) {
            let err_out = extract_git_error_output(&out);
            let mut err = WorkspaceFilesError::git_command_failed("Git stage failed");
            if !err_out.is_empty() {
                err = err.with_details(error_details(&err_out, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = if all {
            "Staged all changes".to_string()
        } else {
            format!("Staged {} path(s)", validated_paths.len())
        };
        Ok(self.build_write_result(root, "stage", summary, output, snapshot))
    }

    pub fn git_unstage(
        &self,
        root: &WorkspaceRoot,
        paths: &[String],
        all: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let validated_paths = if all {
            if !paths.is_empty() {
                validate_write_paths(paths)?;
            }
            Vec::new()
        } else {
            validate_write_paths(paths)?
        };
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let has_head = self.read_head_sha(&root.path)?.is_some();
        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let out = if has_head {
            let mut args: Vec<&str> = vec![
                "--literal-pathspecs",
                "-c",
                "core.quotepath=false",
                "reset",
                "HEAD",
                "--",
            ];
            if !all {
                for path in &validated_paths {
                    args.push(path.as_str());
                }
            }
            self.run_git_with_options(&root.path, &args, timeout, None, false)?
        } else if all {
            let status_out = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "status",
                    "--porcelain=v2",
                    "--branch",
                    "-z",
                    "-uno",
                ],
            )?;
            let has_staged = status_out.status_code == Some(0)
                && parse_porcelain_v2_z(&status_out.stdout)
                    .entries
                    .values()
                    .any(|entry| entry.staged);
            if !has_staged {
                let snapshot = self.read_branch_sync_snapshot(&root.path)?;
                return Ok(self.build_write_result(
                    root,
                    "unstage",
                    "No staged changes to unstage".to_string(),
                    String::new(),
                    snapshot,
                ));
            }
            self.run_git_with_options(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "rm",
                    "--cached",
                    "-r",
                    "-f",
                    "--",
                    ".",
                ],
                timeout,
                None,
                false,
            )?
        } else {
            let mut args: Vec<&str> = vec![
                "--literal-pathspecs",
                "-c",
                "core.quotepath=false",
                "rm",
                "--cached",
                "-r",
                "-f",
                "--ignore-unmatch",
                "--",
            ];
            for path in &validated_paths {
                args.push(path.as_str());
            }
            self.run_git_with_options(&root.path, &args, timeout, None, false)?
        };

        if out.status_code != Some(0) {
            let err_out = extract_git_error_output(&out);
            let mut err = WorkspaceFilesError::git_command_failed("Git unstage failed");
            if !err_out.is_empty() {
                err = err.with_details(error_details(&err_out, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = if all {
            "Unstaged all changes".to_string()
        } else {
            format!("Unstaged {} path(s)", validated_paths.len())
        };
        Ok(self.build_write_result(root, "unstage", summary, output, snapshot))
    }

    pub fn git_discard(
        &self,
        root: &WorkspaceRoot,
        paths: &[String],
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let validated_paths = validate_write_paths(paths)?;
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let mut sandbox_targets = Vec::with_capacity(validated_paths.len());
        for rel in &validated_paths {
            sandbox_targets.push(resolve_nofollow_sandbox_path(&root.path, rel)?);
        }

        let status_out = self.run_git(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "-uall",
            ],
        )?;
        if status_out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git status before discard",
            ));
        }
        let parsed = parse_porcelain_v2_z(&status_out.stdout);

        let mut conflicts = Vec::new();
        let mut untracked_targets = Vec::new();
        let mut tracked_to_restore = Vec::new();

        for (rel, target) in sandbox_targets {
            if let Some(entry) = parsed.entries.get(&rel) {
                if entry.conflicted {
                    conflicts.push(rel);
                } else if entry.index_status == '?' && entry.worktree_status == '?' {
                    untracked_targets.push(target);
                } else if entry.unstaged {
                    tracked_to_restore.push(rel);
                }
            }
        }

        if !conflicts.is_empty() {
            conflicts.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
            return Err(WorkspaceFilesError::git_conflict(
                "Cannot discard unresolved conflicted files",
            )
            .with_details(error_details("", Some(&conflicts))));
        }

        let mut output = String::new();
        if !tracked_to_restore.is_empty() {
            let mut args: Vec<&str> = vec![
                "--literal-pathspecs",
                "-c",
                "core.quotepath=false",
                "checkout",
                "--",
            ];
            for path in &tracked_to_restore {
                args.push(path.as_str());
            }
            let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
            let out = self.run_git_with_options(&root.path, &args, timeout, None, false)?;
            if out.status_code != Some(0) {
                let err_out = extract_git_error_output(&out);
                let mut err = WorkspaceFilesError::git_command_failed("Git discard failed");
                if !err_out.is_empty() {
                    err = err.with_details(error_details(&err_out, None));
                }
                return Err(err);
            }
            output = combine_git_output(&out);
        }

        for target in &untracked_targets {
            remove_untracked_sandbox_target(target)?;
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let discarded_count = tracked_to_restore.len() + untracked_targets.len();
        let summary = format!("Discarded changes for {discarded_count} path(s)");
        Ok(self.build_write_result(root, "discard", summary, output, snapshot))
    }

    pub fn git_commit(
        &self,
        root: &WorkspaceRoot,
        message: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        if message.contains('\0')
            || message.chars().count() > MAX_GIT_COMMIT_MESSAGE_LEN
            || message.trim().is_empty()
        {
            return Err(WorkspaceFilesError::validation_error(
                "Commit message is required",
            ));
        }
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let in_progress_op = self.detect_in_progress_op(&root.path)?;
        let status_out = self.run_git(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "-uno",
            ],
        )?;
        if status_out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to read Git status before commit",
            ));
        }
        let parsed = parse_porcelain_v2_z(&status_out.stdout);
        let mut conflicted_files: Vec<String> = parsed
            .entries
            .values()
            .filter(|entry| entry.conflicted)
            .map(|entry| entry.path.clone())
            .collect();
        if !conflicted_files.is_empty() {
            conflicted_files.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
            return Err(WorkspaceFilesError::git_conflict(
                "Cannot commit with unresolved conflicts",
            )
            .with_details(error_details("", Some(&conflicted_files))));
        }
        let has_staged = parsed.entries.values().any(|entry| entry.staged);
        if !has_staged && in_progress_op.is_none() {
            return Err(WorkspaceFilesError::git_nothing_to_commit(
                "No staged changes to commit",
            ));
        }

        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(
            &root.path,
            &["-c", "core.quotepath=false", "commit", "-F", "-"],
            timeout,
            Some(message.as_bytes()),
            false,
        )?;
        if out.status_code != Some(0) {
            let combined = combine_git_output(&out);
            let stderr_text = if !out.stderr.trim_ascii().is_empty() {
                sanitize_git_output(&out.stderr, MAX_GIT_OUTPUT_BYTES)
            } else {
                combined.clone()
            };
            let lower = combined.to_ascii_lowercase();
            let mut err = if is_nothing_to_commit_error(&lower) {
                WorkspaceFilesError::git_nothing_to_commit("No staged changes to commit")
            } else {
                WorkspaceFilesError::git_command_failed("Git commit failed")
            };
            if !stderr_text.is_empty() {
                err = err.with_details(error_details(&stderr_text, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = match snapshot.head_sha.as_deref() {
            Some(sha) => format!("Committed {}", sha.get(..8).unwrap_or(sha)),
            None => "Committed changes".to_string(),
        };
        Ok(self.build_write_result(root, "commit", summary, output, snapshot))
    }

    fn ref_exists(&self, root_path: &str, full_ref: &str) -> Result<bool, WorkspaceFilesError> {
        let out = self.run_git(root_path, &["show-ref", "--verify", "--quiet", full_ref])?;
        Ok(out.status_code == Some(0))
    }

    fn resolve_commit_for_write(
        &self,
        root_path: &str,
        spec: &str,
        not_found_is_commit: bool,
    ) -> Result<String, WorkspaceFilesError> {
        let target = format!("{spec}^{{commit}}");
        let out = self.run_git(root_path, &["rev-parse", "--verify", "--quiet", &target])?;
        if out.status_code != Some(0) {
            return Err(if not_found_is_commit {
                WorkspaceFilesError::git_commit_not_found("Git commit not found")
            } else {
                WorkspaceFilesError::git_ref_not_found("Git reference not found")
            });
        }
        let resolved = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if resolved.is_empty() {
            return Err(if not_found_is_commit {
                WorkspaceFilesError::git_commit_not_found("Git commit not found")
            } else {
                WorkspaceFilesError::git_ref_not_found("Git reference not found")
            });
        }
        Ok(resolved)
    }

    fn resolve_checkout_target(
        &self,
        root_path: &str,
        target_ref: &str,
    ) -> Result<CheckoutTarget, WorkspaceFilesError> {
        let valid = validate_git_ref_name(target_ref)?;
        if let Some(local_name) = valid.strip_prefix("refs/heads/") {
            if local_name.is_empty() {
                return Err(WorkspaceFilesError::invalid_git_ref(
                    "Invalid Git branch name",
                ));
            }
            if !self.ref_exists(root_path, &valid)? {
                return Err(WorkspaceFilesError::git_ref_not_found(
                    "Git branch not found",
                ));
            }
            return Ok(CheckoutTarget::Local(local_name.to_string()));
        }
        if let Some(remote_rest) = valid.strip_prefix("refs/remotes/") {
            if !self.ref_exists(root_path, &valid)? {
                return Err(WorkspaceFilesError::git_ref_not_found(
                    "Git remote branch not found",
                ));
            }
            let remotes = self.list_remotes(root_path)?;
            let matched = remotes
                .iter()
                .filter_map(|r| {
                    remote_rest
                        .strip_prefix(r.as_str())
                        .and_then(|s| s.strip_prefix('/'))
                        .map(|branch| (r.as_str(), branch))
                })
                .max_by_key(|(r, _)| r.len());
            let Some((remote, local_name)) = matched.or_else(|| remote_rest.split_once('/')) else {
                return Err(WorkspaceFilesError::git_ref_not_found(
                    "Git remote branch not found",
                ));
            };
            if remote.is_empty() || local_name.is_empty() || local_name == "HEAD" {
                return Err(WorkspaceFilesError::invalid_git_ref(
                    "Invalid Git remote branch name",
                ));
            }
            if self.ref_exists(root_path, &format!("refs/heads/{local_name}"))? {
                return Err(WorkspaceFilesError::git_branch_exists(format!(
                    "Local branch '{local_name}' already exists"
                )));
            }
            return Ok(CheckoutTarget::Remote {
                remote_ref: format!("{remote}/{local_name}"),
                local_name: local_name.to_string(),
            });
        }
        if valid.starts_with("refs/") || valid == "HEAD" {
            return Err(WorkspaceFilesError::git_ref_not_found(
                "Git branch not found",
            ));
        }

        if self.ref_exists(root_path, &format!("refs/heads/{valid}"))? {
            return Ok(CheckoutTarget::Local(valid));
        }
        let full_remote = format!("refs/remotes/{valid}");
        if self.ref_exists(root_path, &full_remote)? {
            let remotes = self.list_remotes(root_path)?;
            let matched = remotes
                .iter()
                .filter_map(|r| {
                    valid
                        .strip_prefix(r.as_str())
                        .and_then(|s| s.strip_prefix('/'))
                        .map(|branch| (r.as_str(), branch))
                })
                .max_by_key(|(r, _)| r.len());
            let Some((remote, local_name)) = matched.or_else(|| valid.split_once('/')) else {
                return Err(WorkspaceFilesError::git_ref_not_found(
                    "Git remote branch not found",
                ));
            };
            if remote.is_empty() || local_name.is_empty() || local_name == "HEAD" {
                return Err(WorkspaceFilesError::invalid_git_ref(
                    "Invalid Git remote branch name",
                ));
            }
            if self.ref_exists(root_path, &format!("refs/heads/{local_name}"))? {
                return Err(WorkspaceFilesError::git_branch_exists(format!(
                    "Local branch '{local_name}' already exists"
                )));
            }
            return Ok(CheckoutTarget::Remote {
                remote_ref: format!("{remote}/{local_name}"),
                local_name: local_name.to_string(),
            });
        }

        Err(WorkspaceFilesError::git_ref_not_found(
            "Git branch not found",
        ))
    }

    pub fn git_checkout(
        &self,
        root: &WorkspaceRoot,
        target_ref: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let _validated = validate_git_ref_name(target_ref)?;
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let before = self.read_branch_sync_snapshot(&root.path)?;
        if before.in_progress_op.is_some() || !before.conflicted_files.is_empty() {
            let mut err = WorkspaceFilesError::git_conflict(
                "Repository has unresolved conflicts or an operation in progress",
            );
            if !before.conflicted_files.is_empty() {
                err = err.with_details(error_details("", Some(&before.conflicted_files)));
            }
            return Err(err);
        }

        let target = self.resolve_checkout_target(&root.path, target_ref)?;
        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let (owned_args, summary) = match target {
            CheckoutTarget::Local(name) => (
                vec![
                    "-c".to_string(),
                    "core.quotepath=false".to_string(),
                    "checkout".to_string(),
                    name.clone(),
                    "--".to_string(),
                ],
                format!("Checked out {name}"),
            ),
            CheckoutTarget::Remote {
                remote_ref,
                local_name,
            } => (
                vec![
                    "-c".to_string(),
                    "core.quotepath=false".to_string(),
                    "checkout".to_string(),
                    "--track".to_string(),
                    "-b".to_string(),
                    local_name.clone(),
                    format!("refs/remotes/{remote_ref}"),
                    "--".to_string(),
                ],
                format!("Checked out tracking branch {local_name}"),
            ),
        };
        let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        let out = self.run_git_with_options(&root.path, &arg_refs, timeout, None, false)?;
        if out.status_code != Some(0) {
            let combined = combine_git_output(&out);
            let stderr_text = if !out.stderr.trim_ascii().is_empty() {
                sanitize_git_output(&out.stderr, MAX_GIT_OUTPUT_BYTES)
            } else {
                combined.clone()
            };
            let lower = combined.to_ascii_lowercase();
            let mut err = if is_dirty_worktree_error(&lower) {
                WorkspaceFilesError::git_dirty_worktree(
                    "Local uncommitted changes would be overwritten by checkout",
                )
            } else {
                WorkspaceFilesError::git_command_failed("Git checkout failed")
            };
            if !stderr_text.is_empty() {
                err = err.with_details(error_details(&stderr_text, None));
            }
            return Err(err);
        }

        self.clear_worktree_cache();
        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        Ok(self.build_write_result(root, "checkout", summary, output, snapshot))
    }

    pub fn git_create_branch(
        &self,
        root: &WorkspaceRoot,
        name: &str,
        start_point: Option<&str>,
        checkout: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let valid_name = validate_short_branch_name(name)?;
        let validated_start = match start_point {
            Some(raw) if !raw.is_empty() => {
                if is_hex_commit_sha(raw) {
                    Some((raw.to_string(), true))
                } else {
                    Some((validate_git_ref_name(raw)?, false))
                }
            }
            _ => None,
        };
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        if self.ref_exists(&root.path, &format!("refs/heads/{valid_name}"))? {
            return Err(WorkspaceFilesError::git_branch_exists(format!(
                "Branch '{valid_name}' already exists"
            )));
        }
        if checkout {
            let before = self.read_branch_sync_snapshot(&root.path)?;
            if before.in_progress_op.is_some() || !before.conflicted_files.is_empty() {
                let mut err = WorkspaceFilesError::git_conflict(
                    "Repository has unresolved conflicts or an operation in progress",
                );
                if !before.conflicted_files.is_empty() {
                    err = err.with_details(error_details("", Some(&before.conflicted_files)));
                }
                return Err(err);
            }
        }
        let resolved_start = match validated_start {
            Some((ref sp, is_sha)) => Some(self.resolve_commit_for_write(&root.path, sp, is_sha)?),
            None => None,
        };

        let mut owned_args = vec!["-c".to_string(), "core.quotepath=false".to_string()];
        if checkout {
            owned_args.push("checkout".to_string());
            owned_args.push("-b".to_string());
            owned_args.push(valid_name.clone());
            if let Some(ref sha) = resolved_start {
                owned_args.push(sha.clone());
            }
            owned_args.push("--".to_string());
        } else {
            owned_args.push("branch".to_string());
            owned_args.push("--".to_string());
            owned_args.push(valid_name.clone());
            if let Some(ref sha) = resolved_start {
                owned_args.push(sha.clone());
            }
        }
        let arg_refs: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(&root.path, &arg_refs, timeout, None, false)?;
        if out.status_code != Some(0) {
            let combined = combine_git_output(&out);
            let err_out = extract_git_error_output(&out);
            let lower = combined.to_ascii_lowercase();
            let mut err = if checkout && is_dirty_worktree_error(&lower) {
                WorkspaceFilesError::git_dirty_worktree(
                    "Local uncommitted changes would be overwritten by checkout",
                )
            } else {
                WorkspaceFilesError::git_command_failed("Failed to create Git branch")
            };
            if !err_out.is_empty() {
                err = err.with_details(error_details(&err_out, None));
            }
            return Err(err);
        }

        if checkout {
            self.clear_worktree_cache();
        }
        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = if checkout {
            format!("Created and checked out branch {valid_name}")
        } else {
            format!("Created branch {valid_name}")
        };
        Ok(self.build_write_result(root, "branch-create", summary, output, snapshot))
    }

    pub fn git_delete_branch(
        &self,
        root: &WorkspaceRoot,
        name: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let trimmed = name.strip_prefix("refs/heads/").unwrap_or(name);
        let valid_name = validate_short_branch_name(trimmed)?;
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        if !self.ref_exists(&root.path, &format!("refs/heads/{valid_name}"))? {
            return Err(WorkspaceFilesError::git_ref_not_found(
                "Git branch not found",
            ));
        }

        let before = self.read_branch_sync_snapshot(&root.path)?;
        if before.head_branch.as_deref() == Some(valid_name.as_str()) {
            return Err(WorkspaceFilesError::git_branch_checked_out(
                "Cannot delete the currently checked out branch",
            ));
        }
        // Query live worktrees without TTL cache so freshly added worktrees cannot be missed.
        if let Ok(wt_out) = self.run_git(&root.path, &["worktree", "list", "--porcelain"]) {
            if wt_out.status_code == Some(0) {
                let worktrees = parse_worktree_list_porcelain(&wt_out.stdout);
                if worktrees
                    .iter()
                    .any(|wt| wt.branch.as_deref() == Some(valid_name.as_str()))
                {
                    return Err(WorkspaceFilesError::git_branch_checked_out(
                        "Cannot delete a branch checked out in a linked worktree",
                    ));
                }
            }
        }

        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "branch",
                "-d",
                "--",
                &valid_name,
            ],
            timeout,
            None,
            false,
        )?;
        if out.status_code != Some(0) {
            let combined = combine_git_output(&out);
            let stderr_text = if !out.stderr.trim_ascii().is_empty() {
                sanitize_git_output(&out.stderr, MAX_GIT_OUTPUT_BYTES)
            } else {
                combined.clone()
            };
            let lower = combined.to_ascii_lowercase();
            let mut err = if is_unmerged_branch_error(&lower) {
                WorkspaceFilesError::git_branch_unmerged(
                    "Branch is not fully merged and cannot be safely deleted",
                )
            } else if is_branch_checked_out_error(&lower) {
                WorkspaceFilesError::git_branch_checked_out(
                    "Cannot delete a branch that is currently checked out",
                )
            } else {
                WorkspaceFilesError::git_command_failed("Failed to delete Git branch")
            };
            if !stderr_text.is_empty() {
                err = err.with_details(error_details(&stderr_text, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = format!("Deleted branch {valid_name}");
        Ok(self.build_write_result(root, "branch-delete", summary, output, snapshot))
    }

    pub fn git_merge(
        &self,
        root: &WorkspaceRoot,
        target_ref: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let valid_ref = validate_git_ref_name(target_ref)?;
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let before = self.read_branch_sync_snapshot(&root.path)?;
        if before.in_progress_op.is_some() || !before.conflicted_files.is_empty() {
            let mut err = WorkspaceFilesError::git_conflict(
                "Repository has unresolved conflicts or an operation in progress",
            );
            if !before.conflicted_files.is_empty() {
                err = err.with_details(error_details("", Some(&before.conflicted_files)));
            }
            return Err(err);
        }
        if before.head_branch.is_none() {
            return Err(WorkspaceFilesError::git_detached_head(
                "Cannot merge on a detached HEAD",
            ));
        }
        let _resolved = self.resolve_commit_for_write(&root.path, &valid_ref, false)?;

        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "merge",
                "--no-edit",
                "--",
                &valid_ref,
            ],
            timeout,
            None,
            false,
        )?;
        if out.status_code != Some(0) {
            let after = self.read_branch_sync_snapshot(&root.path).ok();
            let combined = combine_git_output(&out);
            let stderr_text = if !out.stderr.trim_ascii().is_empty() {
                sanitize_git_output(&out.stderr, MAX_GIT_OUTPUT_BYTES)
            } else {
                combined.clone()
            };
            let lower = combined.to_ascii_lowercase();
            let conflicted_files = after
                .as_ref()
                .map(|s| s.conflicted_files.clone())
                .unwrap_or_default();
            let has_op = after.as_ref().is_some_and(|s| s.in_progress_op.is_some());

            if !conflicted_files.is_empty() || has_op || is_conflict_error(&lower) {
                let mut err = WorkspaceFilesError::git_conflict("Git merge resulted in conflicts");
                let details = error_details(&stderr_text, Some(&conflicted_files));
                if details.as_object().is_some_and(|m| !m.is_empty()) {
                    err = err.with_details(details);
                }
                return Err(err);
            }
            if is_dirty_worktree_error(&lower) {
                let mut err = WorkspaceFilesError::git_dirty_worktree(
                    "Local uncommitted changes would be overwritten by merge",
                );
                if !stderr_text.is_empty() {
                    err = err.with_details(error_details(&stderr_text, None));
                }
                return Err(err);
            }
            let mut err = WorkspaceFilesError::git_command_failed("Git merge failed");
            if !stderr_text.is_empty() {
                err = err.with_details(error_details(&stderr_text, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = format!("Merged {valid_ref}");
        Ok(self.build_write_result(root, "merge", summary, output, snapshot))
    }

    pub fn git_cherry_pick(
        &self,
        root: &WorkspaceRoot,
        sha: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        if !is_hex_commit_sha(sha) {
            return Err(WorkspaceFilesError::invalid_git_ref(
                "Invalid Git commit SHA",
            ));
        }
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let before = self.read_branch_sync_snapshot(&root.path)?;
        if before.in_progress_op.is_some() || !before.conflicted_files.is_empty() {
            let mut err = WorkspaceFilesError::git_conflict(
                "Repository has unresolved conflicts or an operation in progress",
            );
            if !before.conflicted_files.is_empty() {
                err = err.with_details(error_details("", Some(&before.conflicted_files)));
            }
            return Err(err);
        }
        let resolved_sha = self.resolve_commit_for_write(&root.path, sha, true)?;

        let parents_out = self.run_git(
            &root.path,
            &["rev-list", "--parents", "-n", "1", &resolved_sha],
        )?;
        if parents_out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to inspect commit parents",
            ));
        }
        let parent_count = String::from_utf8_lossy(&parents_out.stdout)
            .split_whitespace()
            .skip(1)
            .count();
        if parent_count > 1 {
            return Err(WorkspaceFilesError::git_merge_commit_unsupported(
                "Cherry-picking merge commits is not supported",
            ));
        }

        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "cherry-pick",
                "--",
                &resolved_sha,
            ],
            timeout,
            None,
            false,
        )?;
        if out.status_code != Some(0) {
            let after = self.read_branch_sync_snapshot(&root.path).ok();
            let combined = combine_git_output(&out);
            let stderr_text = if !out.stderr.trim_ascii().is_empty() {
                sanitize_git_output(&out.stderr, MAX_GIT_OUTPUT_BYTES)
            } else {
                combined.clone()
            };
            let lower = combined.to_ascii_lowercase();
            let conflicted_files = after
                .as_ref()
                .map(|s| s.conflicted_files.clone())
                .unwrap_or_default();
            let has_op = after.as_ref().is_some_and(|s| s.in_progress_op.is_some());

            if !conflicted_files.is_empty() || has_op || is_conflict_error(&lower) {
                let mut err =
                    WorkspaceFilesError::git_conflict("Git cherry-pick resulted in conflicts");
                let details = error_details(&stderr_text, Some(&conflicted_files));
                if details.as_object().is_some_and(|m| !m.is_empty()) {
                    err = err.with_details(details);
                }
                return Err(err);
            }
            if is_dirty_worktree_error(&lower) {
                let mut err = WorkspaceFilesError::git_dirty_worktree(
                    "Local uncommitted changes would be overwritten by cherry-pick",
                );
                if !stderr_text.is_empty() {
                    err = err.with_details(error_details(&stderr_text, None));
                }
                return Err(err);
            }
            let mut err = WorkspaceFilesError::git_command_failed("Git cherry-pick failed");
            if !stderr_text.is_empty() {
                err = err.with_details(error_details(&stderr_text, None));
            }
            return Err(err);
        }

        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let short = resolved_sha.get(..8).unwrap_or(&resolved_sha);
        let summary = format!("Cherry-picked {short}");
        Ok(self.build_write_result(root, "cherry-pick", summary, output, snapshot))
    }

    pub fn git_abort(
        &self,
        root: &WorkspaceRoot,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        self.ensure_git_repo(&root.path)?;
        let _guard = self.acquire_write_lock(&root.path)?;

        let Some(op) = self.detect_in_progress_op(&root.path)? else {
            return Err(WorkspaceFilesError::git_no_op_in_progress(
                "No Git operation is currently in progress",
            ));
        };
        let (subcmd, label) = match op {
            WorkspaceGitInProgressOp::Merge => ("merge", "merge"),
            WorkspaceGitInProgressOp::CherryPick => ("cherry-pick", "cherry-pick"),
            WorkspaceGitInProgressOp::Revert => ("revert", "revert"),
            WorkspaceGitInProgressOp::Rebase => ("rebase", "rebase"),
        };

        let timeout = Duration::from_secs_f64(DEFAULT_GIT_LOCAL_WRITE_TIMEOUT_SECONDS);
        let out = self.run_git_with_options(
            &root.path,
            &["-c", "core.quotepath=false", subcmd, "--abort"],
            timeout,
            None,
            false,
        )?;
        if out.status_code != Some(0) {
            let err_out = extract_git_error_output(&out);
            let mut err = WorkspaceFilesError::git_command_failed("Git abort failed");
            if !err_out.is_empty() {
                err = err.with_details(error_details(&err_out, None));
            }
            return Err(err);
        }

        self.clear_worktree_cache();
        let snapshot = self.read_branch_sync_snapshot(&root.path)?;
        let output = combine_git_output(&out);
        let summary = format!("Aborted {label}");
        Ok(self.build_write_result(root, "abort", summary, output, snapshot))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    use tempfile::tempdir;

    use super::*;
    use crate::models::build_workspace_roots;
    use crate::service::WorkspaceFilesService;

    fn git_out(cwd: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("git must execute");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn init_repo_with_commit(dir: &Path, name: &str, content: &str) {
        git_out(dir, &["init", "-b", "main"]);
        git_out(dir, &["config", "user.email", "tester@example.com"]);
        git_out(dir, &["config", "user.name", "Tester"]);
        fs::write(dir.join(name), content).unwrap();
        git_out(dir, &["add", "."]);
        git_out(dir, &["commit", "-m", "initial commit"]);
    }

    #[test]
    fn sanitize_git_output_strips_ansi_and_truncates_utf8_safely() {
        let raw =
            "\x1b[31m错误：\x1b[0m\x1b]0;window title\x07你好世界\r\n第二行\x1b[1;32m!\x1b[0m";
        assert_eq!(
            sanitize_git_output(raw.as_bytes(), 128),
            "错误：你好世界\n第二行!"
        );

        let long_cjk = "中文".repeat(50);
        let truncated = sanitize_git_output(long_cjk.as_bytes(), 10);
        assert!(truncated.len() <= 10);
        assert_eq!(truncated, "中文中");
    }

    #[test]
    fn write_lock_serializes_main_repo_and_linked_worktree_on_common_gitdir() {
        let outer = tempdir().unwrap();
        let repo = outer.path().join("repo");
        let wt = outer.path().join("repo-wt");
        fs::create_dir_all(&repo).unwrap();
        init_repo_with_commit(&repo, "a.txt", "base\n");
        git_out(
            &repo,
            &["worktree", "add", "-b", "wt", &wt.to_string_lossy()],
        );

        let reader = LocalWorkspaceGitReader::default();
        let common_main = reader
            .resolve_git_common_dir(&repo.to_string_lossy())
            .unwrap();
        let common_wt = reader
            .resolve_git_common_dir(&wt.to_string_lossy())
            .unwrap();
        assert_eq!(
            canonical_lock_identity(&common_main),
            canonical_lock_identity(&common_wt)
        );

        let lock = Arc::new(WorkspaceGitWriteLock::new());
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for (path, common) in [
            (repo.to_string_lossy().to_string(), common_main.clone()),
            (wt.to_string_lossy().to_string(), common_wt.clone()),
            (repo.to_string_lossy().to_string(), common_main),
            (wt.to_string_lossy().to_string(), common_wt),
        ] {
            let lock = Arc::clone(&lock);
            let active = Arc::clone(&active);
            let max_active = Arc::clone(&max_active);
            handles.push(thread::spawn(move || {
                for _ in 0..5 {
                    let _guard = lock.acquire(&path, Some(&common));
                    let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_active.fetch_max(now, Ordering::SeqCst);
                    thread::sleep(Duration::from_millis(8));
                    active.fetch_sub(1, Ordering::SeqCst);
                }
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(max_active.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn remote_sync_covers_fetch_prune_pull_modes_conflicts_push_and_injection() {
        let outer = tempdir().unwrap();
        let bare = outer.path().join("origin.git");
        let repo_a = outer.path().join("repo_a");
        let repo_b = outer.path().join("repo_b");
        fs::create_dir_all(&repo_a).unwrap();
        git_out(
            outer.path(),
            &["init", "--bare", "-b", "main", "origin.git"],
        );
        init_repo_with_commit(&repo_a, "shared.txt", "line1\nline2\n");
        git_out(
            &repo_a,
            &["remote", "add", "origin", &bare.to_string_lossy()],
        );

        let service = WorkspaceFilesService::default();
        let roots_a = build_workspace_roots(&repo_a.to_string_lossy(), &[], &[]);

        // Push without upstream and without set_upstream -> 422 workspace_git_no_upstream
        let no_up = service.git_push(&roots_a, "main", None, false).unwrap_err();
        assert_eq!(no_up.code, "workspace_git_no_upstream");
        assert_eq!(no_up.status_code, 422);

        // Injection in remote rejected -> 422 workspace_git_invalid_ref
        for bad in ["-f", "--upload-pack=sh", "origin..main", "bad remote"] {
            assert_eq!(
                service
                    .git_fetch(&roots_a, "main", Some(bad), true)
                    .unwrap_err()
                    .code,
                "workspace_git_invalid_ref"
            );
            assert_eq!(
                service
                    .git_push(&roots_a, "main", Some(bad), true)
                    .unwrap_err()
                    .code,
                "workspace_git_invalid_ref"
            );
        }

        // First push with set_upstream=true automatically chooses "origin" and sets upstream.
        let pushed = service.git_push(&roots_a, "main", None, true).unwrap();
        assert_eq!(pushed.operation, "push");
        assert_eq!(pushed.upstream.as_deref(), Some("origin/main"));
        assert_eq!(pushed.ahead, 0);
        assert_eq!(pushed.behind, 0);

        // Clone repo_b from bare remote.
        git_out(
            outer.path(),
            &["clone", &bare.to_string_lossy(), &repo_b.to_string_lossy()],
        );
        git_out(&repo_b, &["config", "user.email", "peer@example.com"]);
        git_out(&repo_b, &["config", "user.name", "Peer"]);
        let roots_b = build_workspace_roots(&repo_b.to_string_lossy(), &[], &[]);

        // Stale remote branch prune via fetch.
        git_out(&repo_b, &["checkout", "-b", "temp-branch"]);
        git_out(&repo_b, &["push", "-u", "origin", "temp-branch"]);
        git_out(&repo_b, &["checkout", "main"]);
        let fetched_a = service
            .git_fetch(&roots_a, "main", Some("origin"), true)
            .unwrap();
        assert_eq!(fetched_a.operation, "fetch");
        assert!(service
            .git_refs(&roots_a, "main")
            .unwrap()
            .refs
            .iter()
            .any(|r| r.name == "origin/temp-branch"));

        git_out(&repo_b, &["push", "origin", "--delete", "temp-branch"]);
        service
            .git_fetch(&roots_a, "main", Some("origin"), true)
            .unwrap();
        assert!(service
            .git_refs(&roots_a, "main")
            .unwrap()
            .refs
            .iter()
            .all(|r| r.name != "origin/temp-branch"));

        // Non-conflicting fast-forward pull.
        fs::write(repo_b.join("peer.txt"), "from peer\n").unwrap();
        git_out(&repo_b, &["add", "peer.txt"]);
        git_out(&repo_b, &["commit", "-m", "peer commit"]);
        git_out(&repo_b, &["push"]);

        let pulled_ff = service
            .git_pull(&roots_a, "main", WorkspaceGitPullMode::FfOnly)
            .unwrap();
        assert_eq!(pulled_ff.operation, "pull");
        assert_eq!(pulled_ff.behind, 0);
        assert!(repo_a.join("peer.txt").exists());

        // Diverged non-conflicting commits: push -> 409 non-ff, pull ff-only -> 409 non-ff, pull merge -> 200.
        fs::write(repo_a.join("a_only.txt"), "a\n").unwrap();
        git_out(&repo_a, &["add", "a_only.txt"]);
        git_out(&repo_a, &["commit", "-m", "a commit"]);

        fs::write(repo_b.join("b_only.txt"), "b\n").unwrap();
        git_out(&repo_b, &["add", "b_only.txt"]);
        git_out(&repo_b, &["commit", "-m", "b commit"]);
        git_out(&repo_b, &["push"]);

        let push_nff = service.git_push(&roots_a, "main", None, false).unwrap_err();
        assert_eq!(push_nff.code, "workspace_git_non_fast_forward");
        assert_eq!(push_nff.status_code, 409);

        let pull_nff = service
            .git_pull(&roots_a, "main", WorkspaceGitPullMode::FfOnly)
            .unwrap_err();
        assert_eq!(pull_nff.code, "workspace_git_non_fast_forward");
        assert_eq!(pull_nff.status_code, 409);

        let pulled_merge = service
            .git_pull(&roots_a, "main", WorkspaceGitPullMode::Merge)
            .unwrap();
        assert_eq!(pulled_merge.operation, "pull");
        assert_eq!(pulled_merge.in_progress_op, None);
        assert!(repo_a.join("b_only.txt").exists());
        service.git_push(&roots_a, "main", None, false).unwrap();

        // Sync repo_b and create conflicting edits on shared.txt.
        service
            .git_pull(&roots_b, "main", WorkspaceGitPullMode::FfOnly)
            .unwrap();
        fs::write(repo_a.join("shared.txt"), "from A\nline2\n").unwrap();
        git_out(&repo_a, &["add", "shared.txt"]);
        git_out(&repo_a, &["commit", "-m", "edit A"]);

        fs::write(repo_b.join("shared.txt"), "from B\nline2\n").unwrap();
        git_out(&repo_b, &["add", "shared.txt"]);
        git_out(&repo_b, &["commit", "-m", "edit B"]);
        git_out(&repo_b, &["push"]);

        let conflict = service
            .git_pull(&roots_a, "main", WorkspaceGitPullMode::Merge)
            .unwrap_err();
        assert_eq!(conflict.code, "workspace_git_conflict");
        assert_eq!(conflict.status_code, 409);
        let details = conflict.details.expect("conflict details must be present");
        let files = details["conflictedFiles"].as_array().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0], "shared.txt");

        // Verify git/changes and git/refs surface inProgressOp == merge & conflictedCount == 1.
        let changes = service.git_changes("r1", &roots_a, Some("main")).unwrap();
        assert_eq!(
            changes.roots[0].in_progress_op,
            Some(WorkspaceGitInProgressOp::Merge)
        );
        assert_eq!(changes.roots[0].conflicted_count, 1);
        let refs = service.git_refs(&roots_a, "main").unwrap();
        assert_eq!(refs.in_progress_op, Some(WorkspaceGitInProgressOp::Merge));

        // Pull again while merge is in progress -> 409 workspace_git_conflict.
        let repeat_conflict = service
            .git_pull(&roots_a, "main", WorkspaceGitPullMode::FfOnly)
            .unwrap_err();
        assert_eq!(repeat_conflict.code, "workspace_git_conflict");

        // Detached HEAD blocks pull/push with 409.
        let head_sha = git_out(&repo_b, &["rev-parse", "HEAD"]);
        git_out(&repo_b, &["checkout", "--detach", &head_sha]);
        assert_eq!(
            service
                .git_pull(&roots_b, "main", WorkspaceGitPullMode::FfOnly)
                .unwrap_err()
                .code,
            "workspace_git_detached_head"
        );
        assert_eq!(
            service
                .git_push(&roots_b, "main", None, false)
                .unwrap_err()
                .code,
            "workspace_git_detached_head"
        );

        // Multiple remotes without "origin" + set_upstream -> 422 workspace_git_remote_required.
        let solo = outer.path().join("solo");
        fs::create_dir_all(&solo).unwrap();
        init_repo_with_commit(&solo, "x.txt", "1\n");
        git_out(&solo, &["remote", "add", "alpha", &bare.to_string_lossy()]);
        git_out(&solo, &["remote", "add", "beta", &bare.to_string_lossy()]);
        let solo_roots = build_workspace_roots(&solo.to_string_lossy(), &[], &[]);
        let remote_req = service
            .git_push(&solo_roots, "main", None, true)
            .unwrap_err();
        assert_eq!(remote_req.code, "workspace_git_remote_required");
        assert_eq!(remote_req.status_code, 422);
    }

    #[test]
    fn git_refs_preserves_refs_on_orphan_branch() {
        let dir = tempdir().unwrap();
        init_repo_with_commit(dir.path(), "main.txt", "main\n");
        git_out(dir.path(), &["checkout", "--orphan", "orphan-branch"]);
        git_out(dir.path(), &["rm", "-rf", "."]);
        let service = WorkspaceFilesService::default();
        let roots = build_workspace_roots(&dir.path().to_string_lossy(), &[], &[]);
        let refs = service.git_refs(&roots, "main").unwrap();
        assert_eq!(refs.head_branch.as_deref(), Some("orphan-branch"));
        assert_eq!(refs.head_sha, None);
        assert!(!refs.is_detached);
        assert!(refs.refs.iter().any(|r| r.name == "main"));
    }

    #[test]
    fn stage_unstage_discard_and_commit_cover_unborn_deleted_untracked_and_conflicts() {
        let outer = tempdir().unwrap();
        let repo = outer.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        git_out(&repo, &["init", "-b", "main"]);
        git_out(&repo, &["config", "user.email", "tester@example.com"]);
        git_out(&repo, &["config", "user.name", "Tester"]);

        let service = WorkspaceFilesService::default();
        let roots = build_workspace_roots(&repo.to_string_lossy(), &[], &[]);

        // 1. Unborn HEAD: stage, unstage single & all, empty commit rejected, multiline commit succeeds.
        fs::write(repo.join("a.txt"), "hello\n").unwrap();
        fs::write(repo.join("b.txt"), "world\n").unwrap();

        assert_eq!(
            service
                .git_commit(&roots, "main", "empty staged")
                .unwrap_err()
                .code,
            "workspace_git_nothing_to_commit"
        );
        assert_eq!(
            service.git_commit(&roots, "main", "   ").unwrap_err().code,
            "validation_error"
        );

        let st_all = service.git_stage(&roots, "main", &[], true).unwrap();
        assert_eq!(st_all.operation, "stage");
        assert_eq!(
            service
                .git_changes("r1", &roots, Some("main"))
                .unwrap()
                .roots[0]
                .staged_count,
            2
        );

        service
            .git_unstage(&roots, "main", &["b.txt".into()], false)
            .unwrap();
        let after_single = service.git_changes("r1", &roots, Some("main")).unwrap();
        assert_eq!(after_single.roots[0].staged_count, 1);
        assert_eq!(after_single.roots[0].unstaged_count, 1);

        service.git_unstage(&roots, "main", &[], true).unwrap();
        assert_eq!(
            service
                .git_changes("r1", &roots, Some("main"))
                .unwrap()
                .roots[0]
                .staged_count,
            0
        );
        // Unborn unstage all when nothing staged is a clean no-op.
        service.git_unstage(&roots, "main", &[], true).unwrap();

        service
            .git_stage(&roots, "main", &["a.txt".into(), "b.txt".into()], false)
            .unwrap();
        let committed = service
            .git_commit(&roots, "main", "feat: initial\n\nmultiline body --all")
            .unwrap();
        assert_eq!(committed.operation, "commit");
        assert!(committed.head_sha.is_some());
        let msg = git_out(&repo, &["log", "-1", "--format=%B"]);
        assert!(msg.contains("multiline body --all"));

        // 2. Stage deleted tracked file & unstage on normal HEAD.
        fs::remove_file(repo.join("b.txt")).unwrap();
        service
            .git_stage(&roots, "main", &["b.txt".into()], false)
            .unwrap();
        assert_eq!(
            service
                .git_changes("r1", &roots, Some("main"))
                .unwrap()
                .roots[0]
                .staged_count,
            1
        );
        service
            .git_unstage(&roots, "main", &["b.txt".into()], false)
            .unwrap();
        assert_eq!(
            service
                .git_changes("r1", &roots, Some("main"))
                .unwrap()
                .roots[0]
                .staged_count,
            0
        );

        // 3. Discard: restores deleted/modified tracked file, deletes untracked file, preserves staged new file.
        fs::write(repo.join("a.txt"), "changed\n").unwrap();
        fs::write(repo.join("untracked.txt"), "temp\n").unwrap();
        fs::write(repo.join("staged_new.txt"), "keep me\n").unwrap();
        service
            .git_stage(&roots, "main", &["staged_new.txt".into()], false)
            .unwrap();

        service
            .git_discard(
                &roots,
                "main",
                &[
                    "a.txt".into(),
                    "b.txt".into(),
                    "untracked.txt".into(),
                    "staged_new.txt".into(),
                ],
            )
            .unwrap();
        assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "hello\n");
        assert_eq!(fs::read_to_string(repo.join("b.txt")).unwrap(), "world\n");
        assert!(!repo.join("untracked.txt").exists());
        assert!(repo.join("staged_new.txt").exists());
        assert_eq!(
            service
                .git_changes("r1", &roots, Some("main"))
                .unwrap()
                .roots[0]
                .staged_count,
            1
        );

        // 4. Empty paths, traversal, and .git blocked.
        assert_eq!(
            service.git_discard(&roots, "main", &[]).unwrap_err().code,
            "validation_error"
        );
        assert_eq!(
            service
                .git_discard(&roots, "main", &["../evil".into()])
                .unwrap_err()
                .code,
            "workspace_path_invalid"
        );
        assert_eq!(
            service
                .git_stage(&roots, "main", &[".git/config".into()], false)
                .unwrap_err()
                .code,
            "workspace_path_forbidden"
        );
        assert_eq!(
            service
                .git_discard(&roots, "main", &[".git/config".into()])
                .unwrap_err()
                .code,
            "workspace_path_forbidden"
        );

        // 5. Commit and discard blocked during unresolved merge conflict.
        service.git_unstage(&roots, "main", &[], true).unwrap();
        fs::remove_file(repo.join("staged_new.txt")).unwrap();
        git_out(&repo, &["checkout", "-b", "side"]);
        fs::write(repo.join("a.txt"), "side change\n").unwrap();
        git_out(&repo, &["add", "a.txt"]);
        git_out(&repo, &["commit", "-m", "side"]);
        git_out(&repo, &["checkout", "main"]);
        fs::write(repo.join("a.txt"), "main change\n").unwrap();
        git_out(&repo, &["add", "a.txt"]);
        git_out(&repo, &["commit", "-m", "main"]);
        let _ = Command::new("git")
            .current_dir(&repo)
            .args(["merge", "side"])
            .output()
            .unwrap();

        let commit_conflict = service
            .git_commit(&roots, "main", "should fail")
            .unwrap_err();
        assert_eq!(commit_conflict.code, "workspace_git_conflict");
        assert_eq!(commit_conflict.status_code, 409);
        assert_eq!(
            commit_conflict.details.unwrap()["conflictedFiles"],
            json!(["a.txt"])
        );

        let discard_conflict = service
            .git_discard(&roots, "main", &["a.txt".into()])
            .unwrap_err();
        assert_eq!(discard_conflict.code, "workspace_git_conflict");
        assert_eq!(discard_conflict.status_code, 409);
    }

    #[test]
    fn discard_untracked_symlink_removes_only_link_not_target() {
        let outer = tempdir().unwrap();
        let repo = outer.path().join("repo");
        fs::create_dir_all(&repo).unwrap();
        init_repo_with_commit(&repo, "target.txt", "precious content\n");

        let target_file = repo.join("target.txt");
        let link_file = repo.join("link.txt");
        #[cfg(unix)]
        let symlink_created = std::os::unix::fs::symlink(&target_file, &link_file).is_ok();
        #[cfg(windows)]
        let symlink_created = std::os::windows::fs::symlink_file(&target_file, &link_file).is_ok();

        if symlink_created {
            let (norm, resolved) =
                resolve_nofollow_sandbox_path(&repo.to_string_lossy(), "link.txt").unwrap();
            assert_eq!(norm, "link.txt");
            assert_eq!(
                resolved.file_name().and_then(|s| s.to_str()),
                Some("link.txt")
            );

            let service = WorkspaceFilesService::default();
            let roots = build_workspace_roots(&repo.to_string_lossy(), &[], &[]);
            service
                .git_discard(&roots, "main", &["link.txt".into()])
                .unwrap();

            assert!(matches!(
                fs::symlink_metadata(&link_file),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound
            ));
            assert_eq!(
                fs::read_to_string(&target_file).unwrap(),
                "precious content\n"
            );
        } else {
            eprintln!(
                "file symlink creation disallowed on host; verifying nofollow via directory junction"
            );
        }

        // On Windows, also verify directory junction (no admin required) is never dereferenced.
        #[cfg(windows)]
        {
            let real_dir = repo.join("real_dir");
            let junction_dir = repo.join("dir_link");
            fs::create_dir_all(&real_dir).unwrap();
            fs::write(real_dir.join("keep.txt"), "precious dir content\n").unwrap();
            let status = Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &junction_dir.to_string_lossy(),
                    &real_dir.to_string_lossy(),
                ])
                .output()
                .expect("mklink /J must run");
            assert!(
                status.status.success(),
                "mklink /J failed: {}",
                String::from_utf8_lossy(&status.stderr)
            );
            let (norm, resolved) =
                resolve_nofollow_sandbox_path(&repo.to_string_lossy(), "dir_link").unwrap();
            assert_eq!(norm, "dir_link");
            assert_eq!(
                resolved.file_name().and_then(|s| s.to_str()),
                Some("dir_link")
            );
            remove_untracked_sandbox_target(&resolved).unwrap();
            assert!(matches!(
                fs::symlink_metadata(&junction_dir),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound
            ));
            assert_eq!(
                fs::read_to_string(real_dir.join("keep.txt")).unwrap(),
                "precious dir content\n"
            );
        }
    }

    #[test]
    fn pathspecs_treat_brackets_and_magic_globs_literally() {
        let outer = tempdir().unwrap();
        let repo = outer.path().join("repo");
        fs::create_dir_all(repo.join("pages")).unwrap();
        init_repo_with_commit(&repo, "a.txt", "base\n");

        let bracket_path = "pages/[id].vue";
        fs::write(repo.join(bracket_path), "<template>v1</template>\n").unwrap();
        fs::write(repo.join("other.txt"), "other\n").unwrap();
        fs::write(repo.join("a.txt"), "modified\n").unwrap();

        let service = WorkspaceFilesService::default();
        let roots = build_workspace_roots(&repo.to_string_lossy(), &[], &[]);

        // Literal glob / magic pathspecs must never expand to unrelated files.
        for magic in ["*", ":(glob)*"] {
            let err = service
                .git_stage(&roots, "main", &[magic.into()], false)
                .unwrap_err();
            assert_eq!(err.code, "workspace_git_command_failed", "magic={magic}");
            assert_eq!(
                service
                    .git_changes("r1", &roots, Some("main"))
                    .unwrap()
                    .roots[0]
                    .staged_count,
                0
            );
        }

        // Literal bracket path stages & unstages only that exact file.
        service
            .git_stage(&roots, "main", &[bracket_path.into()], false)
            .unwrap();
        let after_stage = service.git_changes("r1", &roots, Some("main")).unwrap();
        assert_eq!(after_stage.roots[0].staged_count, 1);
        assert!(after_stage.roots[0]
            .files
            .iter()
            .any(|f| f.path == bracket_path && f.staged));
        assert!(after_stage.roots[0]
            .files
            .iter()
            .any(|f| f.path == "a.txt" && !f.staged));

        // Magic pathspecs must not unstage the literal staged file.
        for magic in ["*", ":(glob)*"] {
            let _ = service.git_unstage(&roots, "main", &[magic.into()], false);
            assert_eq!(
                service
                    .git_changes("r1", &roots, Some("main"))
                    .unwrap()
                    .roots[0]
                    .staged_count,
                1,
                "magic={magic} must not unstage unrelated file"
            );
        }

        service
            .git_unstage(&roots, "main", &[bracket_path.into()], false)
            .unwrap();
        assert_eq!(
            service
                .git_changes("r1", &roots, Some("main"))
                .unwrap()
                .roots[0]
                .staged_count,
            0
        );

        // Commit literal bracket file, modify it, then discard only that path.
        service
            .git_stage(&roots, "main", &[bracket_path.into()], false)
            .unwrap();
        service
            .git_commit(&roots, "main", "add dynamic route")
            .unwrap();
        fs::write(repo.join(bracket_path), "<template>dirty</template>\n").unwrap();
        service
            .git_discard(&roots, "main", &[bracket_path.into()])
            .unwrap();
        assert_eq!(
            fs::read_to_string(repo.join(bracket_path)).unwrap(),
            "<template>v1</template>\n"
        );
        // Unrelated tracked modification remains untouched.
        assert_eq!(
            fs::read_to_string(repo.join("a.txt")).unwrap(),
            "modified\n"
        );
    }

    #[test]
    fn branch_checkout_create_delete_merge_cherry_pick_and_abort_lifecycle() {
        let outer = tempdir().unwrap();
        let bare = outer.path().join("origin.git");
        let repo = outer.path().join("repo");
        let wt = outer.path().join("repo-wt");
        fs::create_dir_all(&repo).unwrap();
        git_out(
            outer.path(),
            &["init", "--bare", "-b", "main", "origin.git"],
        );
        init_repo_with_commit(&repo, "shared.txt", "base\nline2\nline3\n");
        let base_sha = git_out(&repo, &["rev-parse", "HEAD"]);
        git_out(&repo, &["remote", "add", "origin", &bare.to_string_lossy()]);
        git_out(&repo, &["push", "-u", "origin", "main"]);

        // Create remote-only branch origin/feat/remote-one.
        git_out(&repo, &["checkout", "-b", "feat/remote-one"]);
        fs::write(repo.join("remote_one.txt"), "remote\n").unwrap();
        git_out(&repo, &["add", "remote_one.txt"]);
        git_out(&repo, &["commit", "-m", "remote feature"]);
        git_out(&repo, &["push", "-u", "origin", "feat/remote-one"]);
        git_out(&repo, &["checkout", "main"]);
        git_out(&repo, &["branch", "-D", "feat/remote-one"]);

        // Linked worktree checking out wt-branch.
        git_out(
            &repo,
            &["worktree", "add", "-b", "wt-branch", &wt.to_string_lossy()],
        );

        let service = WorkspaceFilesService::default();
        let roots = build_workspace_roots(&repo.to_string_lossy(), &[], &[]);

        // 1. Checkout validation, injection, missing ref.
        for bad in ["-f", "--force", "bad..ref", "main\nfoo"] {
            assert_eq!(
                service.git_checkout(&roots, "main", bad).unwrap_err().code,
                "workspace_git_invalid_ref"
            );
        }
        assert_eq!(
            service
                .git_checkout(&roots, "main", "does-not-exist")
                .unwrap_err()
                .code,
            "workspace_git_ref_not_found"
        );

        // 2. Abort with no op -> 409 workspace_git_no_op_in_progress.
        let no_op = service.git_abort(&roots, "main").unwrap_err();
        assert_eq!(no_op.code, "workspace_git_no_op_in_progress");
        assert_eq!(no_op.status_code, 409);

        // 3. Remote tracking checkout creates local branch feat/remote-one.
        let tracked = service
            .git_checkout(&roots, "main", "refs/remotes/origin/feat/remote-one")
            .unwrap();
        assert_eq!(tracked.operation, "checkout");
        assert_eq!(tracked.head_branch.as_deref(), Some("feat/remote-one"));
        assert_eq!(tracked.upstream.as_deref(), Some("origin/feat/remote-one"));

        // Duplicate remote checkout when local branch exists -> 409 workspace_git_branch_exists.
        assert_eq!(
            service
                .git_checkout(&roots, "main", "origin/feat/remote-one")
                .unwrap_err()
                .code,
            "workspace_git_branch_exists"
        );

        // Local checkout back to main; dirty worktree blocks checkout when target differs.
        service.git_checkout(&roots, "main", "main").unwrap();
        fs::write(repo.join("remote_one.txt"), "local untracked\n").unwrap();
        let dirty_co = service
            .git_checkout(&roots, "main", "feat/remote-one")
            .unwrap_err();
        assert_eq!(dirty_co.code, "workspace_git_dirty_worktree");
        assert_eq!(dirty_co.status_code, 409);
        fs::remove_file(repo.join("remote_one.txt")).unwrap();

        // 4. Branch creation with startPoint and duplicate rejection.
        let created_no_co = service
            .git_create_branch(&roots, "main", "topic-a", Some(&base_sha[..8]), false)
            .unwrap();
        assert_eq!(created_no_co.operation, "branch-create");
        assert_eq!(created_no_co.head_branch.as_deref(), Some("main"));

        assert_eq!(
            service
                .git_create_branch(&roots, "main", "topic-a", None, false)
                .unwrap_err()
                .code,
            "workspace_git_branch_exists"
        );
        assert_eq!(
            service
                .git_create_branch(&roots, "main", "refs/heads/bad", None, false)
                .unwrap_err()
                .code,
            "workspace_git_invalid_ref"
        );
        assert_eq!(
            service
                .git_create_branch(&roots, "main", "HEAD", None, false)
                .unwrap_err()
                .code,
            "workspace_git_invalid_ref"
        );

        let created_co = service
            .git_create_branch(&roots, "main", "topic-b", Some(&base_sha), true)
            .unwrap();
        assert_eq!(created_co.head_branch.as_deref(), Some("topic-b"));

        // Make one commit on topic-b for cherry-pick & unmerged delete tests.
        fs::write(repo.join("pick.txt"), "picked\n").unwrap();
        git_out(&repo, &["add", "pick.txt"]);
        git_out(&repo, &["commit", "-m", "pick me"]);
        let pick_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        // 5. Safe branch delete checks: checked out (HEAD & worktree), unmerged (-d refuses), merged succeeds.
        assert_eq!(
            service
                .git_delete_branch(&roots, "main", "topic-b")
                .unwrap_err()
                .code,
            "workspace_git_branch_checked_out"
        );
        assert_eq!(
            service
                .git_delete_branch(&roots, "main", "wt-branch")
                .unwrap_err()
                .code,
            "workspace_git_branch_checked_out"
        );
        service.git_checkout(&roots, "main", "main").unwrap();
        let unmerged = service
            .git_delete_branch(&roots, "main", "topic-b")
            .unwrap_err();
        assert_eq!(unmerged.code, "workspace_git_branch_unmerged");
        assert_eq!(unmerged.status_code, 409);

        let del_merged = service
            .git_delete_branch(&roots, "main", "refs/heads/topic-a")
            .unwrap();
        assert_eq!(del_merged.operation, "branch-delete");

        // 6. Cherry-pick single-parent commit succeeds; merge commit refused (422).
        let picked = service
            .git_cherry_pick(&roots, "main", &pick_sha[..8])
            .unwrap();
        assert_eq!(picked.operation, "cherry-pick");
        assert!(repo.join("pick.txt").exists());

        // Merge feat/remote-one cleanly to create a 2-parent merge commit.
        let merged = service
            .git_merge(&roots, "main", "feat/remote-one")
            .unwrap();
        assert_eq!(merged.operation, "merge");
        let merge_sha = git_out(&repo, &["rev-parse", "HEAD"]);
        assert_eq!(
            service
                .git_cherry_pick(&roots, "main", &merge_sha)
                .unwrap_err()
                .code,
            "workspace_git_merge_commit_unsupported"
        );

        // 7. Merge conflict + abort recovery.
        git_out(&repo, &["checkout", "-b", "conflict-side"]);
        fs::write(repo.join("shared.txt"), "side\nline2\nline3\n").unwrap();
        git_out(&repo, &["add", "shared.txt"]);
        git_out(&repo, &["commit", "-m", "side edit"]);
        let conflict_sha = git_out(&repo, &["rev-parse", "HEAD"]);

        service.git_checkout(&roots, "main", "main").unwrap();
        fs::write(repo.join("shared.txt"), "main\nline2\nline3\n").unwrap();
        git_out(&repo, &["add", "shared.txt"]);
        git_out(&repo, &["commit", "-m", "main edit"]);

        let merge_conflict = service
            .git_merge(&roots, "main", "conflict-side")
            .unwrap_err();
        assert_eq!(merge_conflict.code, "workspace_git_conflict");
        assert_eq!(
            merge_conflict.details.unwrap()["conflictedFiles"],
            json!(["shared.txt"])
        );
        let aborted_merge = service.git_abort(&roots, "main").unwrap();
        assert_eq!(aborted_merge.operation, "abort");
        assert_eq!(aborted_merge.in_progress_op, None);
        assert!(aborted_merge.conflicted_files.is_empty());

        // 8. Cherry-pick conflict + abort recovery.
        let cp_conflict = service
            .git_cherry_pick(&roots, "main", &conflict_sha)
            .unwrap_err();
        assert_eq!(cp_conflict.code, "workspace_git_conflict");
        assert_eq!(
            cp_conflict.details.unwrap()["conflictedFiles"],
            json!(["shared.txt"])
        );
        let aborted_cp = service.git_abort(&roots, "main").unwrap();
        assert_eq!(aborted_cp.operation, "abort");
        assert_eq!(aborted_cp.in_progress_op, None);
        assert_eq!(
            fs::read_to_string(repo.join("shared.txt")).unwrap(),
            "main\nline2\nline3\n"
        );
    }
}
