use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::dto::{WorkspaceGitDiffResponse, WorkspaceGitFileChange, WorkspaceGitRootChanges};
use crate::errors::WorkspaceFilesError;
use crate::models::{GitWorktreeInfo, WorkspaceGitFileStatus, WorkspaceRoot};
use crate::path_policy::{
    detect_binary, infer_language_hint, resolve_sandboxed_path, BINARY_SNIFF_BYTES,
    DEFAULT_GIT_TIMEOUT_SECONDS,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedStatusEntry {
    pub path: String,
    pub old_path: Option<String>,
    pub status: WorkspaceGitFileStatus,
}

fn collapse_status(index_code: char, worktree_code: char) -> WorkspaceGitFileStatus {
    match (index_code, worktree_code) {
        ('?', '?') => WorkspaceGitFileStatus::Untracked,
        ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D') => WorkspaceGitFileStatus::Unmerged,
        ('R', _) | (_, 'R') => WorkspaceGitFileStatus::Renamed,
        ('C', _) | (_, 'C') => WorkspaceGitFileStatus::Copied,
        ('A', 'D') => WorkspaceGitFileStatus::Deleted,
        ('A', _) | (_, 'A') => WorkspaceGitFileStatus::Added,
        ('D', _) | (_, 'D') => WorkspaceGitFileStatus::Deleted,
        ('T', _) | (_, 'T') => WorkspaceGitFileStatus::TypeChanged,
        _ => WorkspaceGitFileStatus::Modified,
    }
}

fn normalize_git_path(raw: &str) -> String {
    raw.replace('\\', "/").trim_start_matches('/').to_string()
}

fn is_git_internal_path(path: &str) -> bool {
    path.split('/')
        .any(|segment| !segment.is_empty() && segment.eq_ignore_ascii_case(".git"))
}

/// Parse `git status --porcelain=v1 -z -uall` into deduplicated HEAD-relative entries.
pub fn parse_porcelain_z(payload: &[u8]) -> HashMap<String, ParsedStatusEntry> {
    let tokens: Vec<&[u8]> = payload.split(|&b| b == 0).collect();
    let mut entries = HashMap::new();
    let mut index = 0usize;
    while index < tokens.len() {
        let raw_entry = tokens[index];
        index += 1;
        if raw_entry.len() < 4 || raw_entry[2] != b' ' {
            continue;
        }
        let text = String::from_utf8_lossy(raw_entry);
        let mut chars = text.chars();
        let (Some(index_code), Some(worktree_code), Some(' ')) =
            (chars.next(), chars.next(), chars.next())
        else {
            continue;
        };
        let path = normalize_git_path(chars.as_str());
        let mut old_path = None;
        if (matches!(index_code, 'R' | 'C') || matches!(worktree_code, 'R' | 'C'))
            && index < tokens.len()
        {
            let raw_old = tokens[index];
            index += 1;
            if !raw_old.is_empty() {
                old_path = Some(normalize_git_path(&String::from_utf8_lossy(raw_old)));
            }
        }
        if path.is_empty() || is_git_internal_path(&path) {
            continue;
        }
        if old_path.as_deref().is_some_and(is_git_internal_path) {
            old_path = None;
        }
        let status = collapse_status(index_code, worktree_code);
        entries.insert(
            path.clone(),
            ParsedStatusEntry {
                path,
                old_path,
                status,
            },
        );
    }
    entries
}

/// Parse `git diff --numstat -z` output into path -> (insertions, deletions).
pub fn parse_numstat_z(payload: &[u8]) -> HashMap<String, (Option<i64>, Option<i64>)> {
    let tokens: Vec<&[u8]> = payload.split(|&b| b == 0).collect();
    let mut stats = HashMap::new();
    let mut index = 0usize;
    while index < tokens.len() {
        let raw_entry = tokens[index];
        index += 1;
        if raw_entry.is_empty() {
            continue;
        }
        let mut parts = raw_entry.splitn(3, |&b| b == b'\t');
        let (Some(raw_ins), Some(raw_del), Some(raw_path)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let insertions = std::str::from_utf8(raw_ins)
            .ok()
            .and_then(|s| s.parse::<i64>().ok());
        let deletions = std::str::from_utf8(raw_del)
            .ok()
            .and_then(|s| s.parse::<i64>().ok());
        let path = if raw_path.is_empty() {
            if index + 1 < tokens.len() {
                index += 1; // skip old path
                let new_raw = tokens[index];
                index += 1;
                normalize_git_path(&String::from_utf8_lossy(new_raw))
            } else {
                break;
            }
        } else {
            normalize_git_path(&String::from_utf8_lossy(raw_path))
        };
        if !path.is_empty() && !is_git_internal_path(&path) {
            stats.insert(path, (insertions, deletions));
        }
    }
    stats
}

fn merge_numstat(
    mut primary: HashMap<String, (Option<i64>, Option<i64>)>,
    secondary: HashMap<String, (Option<i64>, Option<i64>)>,
) -> HashMap<String, (Option<i64>, Option<i64>)> {
    for (path, (ins, dele)) in secondary {
        primary
            .entry(path)
            .and_modify(|(p_ins, p_del)| {
                *p_ins = match (*p_ins, ins) {
                    (Some(a), Some(b)) => Some(a + b),
                    _ => None,
                };
                *p_del = match (*p_del, dele) {
                    (Some(a), Some(b)) => Some(a + b),
                    _ => None,
                };
            })
            .or_insert((ins, dele));
    }
    primary
}

/// Parse `git worktree list --porcelain`, keeping existing non-bare/non-prunable worktrees.
pub fn parse_worktree_list_porcelain(payload: &[u8]) -> Vec<GitWorktreeInfo> {
    let text = String::from_utf8_lossy(payload);
    let mut worktrees = Vec::new();
    let mut current_path: Option<String> = None;
    let mut current_branch: Option<String> = None;
    let mut is_bare = false;
    let mut is_prunable = false;

    let flush = |worktrees: &mut Vec<GitWorktreeInfo>,
                 current_path: &mut Option<String>,
                 current_branch: &mut Option<String>,
                 is_bare: &mut bool,
                 is_prunable: &mut bool| {
        if let Some(path) = current_path.take() {
            if !*is_bare && !*is_prunable && Path::new(&path).is_dir() {
                worktrees.push(GitWorktreeInfo {
                    path,
                    branch: current_branch.take(),
                });
            }
        }
        *current_branch = None;
        *is_bare = false;
        *is_prunable = false;
    };

    for line in text.lines() {
        if line.trim().is_empty() {
            flush(
                &mut worktrees,
                &mut current_path,
                &mut current_branch,
                &mut is_bare,
                &mut is_prunable,
            );
            continue;
        }
        if let Some(candidate) = line.strip_prefix("worktree ") {
            if current_path.is_some() {
                flush(
                    &mut worktrees,
                    &mut current_path,
                    &mut current_branch,
                    &mut is_bare,
                    &mut is_prunable,
                );
            }
            if !candidate.trim().is_empty() {
                current_path = Some(candidate.to_string());
            }
            continue;
        }
        if current_path.is_none() {
            continue;
        }
        if line == "bare" {
            is_bare = true;
        } else if line == "prunable" || line.starts_with("prunable ") {
            is_prunable = true;
        } else if line == "detached" {
            current_branch = None;
        } else if let Some(raw_ref) = line.strip_prefix("branch ") {
            let trimmed = raw_ref.trim();
            current_branch = trimmed
                .strip_prefix("refs/heads/")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
        }
    }

    flush(
        &mut worktrees,
        &mut current_path,
        &mut current_branch,
        &mut is_bare,
        &mut is_prunable,
    );
    worktrees
}

fn split_lines_keep_ends(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split_inclusive('\n').collect()
}

/// Build a bounded unified diff (3-line context) between two text blobs.
fn build_unified_diff(
    rel_path: &str,
    old_path: Option<&str>,
    original_exists: bool,
    modified_exists: bool,
    original_content: &str,
    modified_content: &str,
    max_chars: usize,
) -> (String, bool) {
    if original_exists == modified_exists && original_content == modified_content {
        return (String::new(), false);
    }
    let from_name = if original_exists {
        format!("a/{}", old_path.unwrap_or(rel_path))
    } else {
        "/dev/null".to_string()
    };
    let to_name = if modified_exists {
        format!("b/{rel_path}")
    } else {
        "/dev/null".to_string()
    };

    let old_lines = if original_exists {
        split_lines_keep_ends(original_content)
    } else {
        Vec::new()
    };
    let new_lines = if modified_exists {
        split_lines_keep_ends(modified_content)
    } else {
        Vec::new()
    };

    // Trim shared prefix/suffix before running bounded LCS for fast diffs on large files.
    let mut prefix = 0usize;
    let min_len = old_lines.len().min(new_lines.len());
    while prefix < min_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (old_lines.len() - prefix)
        && suffix < (new_lines.len() - prefix)
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid = &old_lines[prefix..old_lines.len() - suffix];
    let new_mid = &new_lines[prefix..new_lines.len() - suffix];

    let mut diff_lines: Vec<String> = Vec::new();
    diff_lines.push(format!("--- {from_name}\n"));
    diff_lines.push(format!("+++ {to_name}\n"));

    const CONTEXT: usize = 3;
    let ctx_start = prefix.saturating_sub(CONTEXT);
    let ctx_end_old = (old_lines.len() - suffix + CONTEXT).min(old_lines.len());
    let ctx_end_new = (new_lines.len() - suffix + CONTEXT).min(new_lines.len());
    let old_start = if old_lines.is_empty() {
        0
    } else {
        ctx_start + 1
    };
    let new_start = if new_lines.is_empty() {
        0
    } else {
        ctx_start + 1
    };
    let old_count = ctx_end_old.saturating_sub(ctx_start);
    let new_count = ctx_end_new.saturating_sub(ctx_start);
    diff_lines.push(format!(
        "@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
    ));

    for line in &old_lines[ctx_start..prefix] {
        diff_lines.push(format!(" {line}"));
    }

    // Use simple LCS when middle block is small, else emit delete-then-add block cleanly.
    if old_mid.len().saturating_mul(new_mid.len()) <= 400_000 {
        let m = old_mid.len();
        let n = new_mid.len();
        let mut dp = vec![0u32; (m + 1) * (n + 1)];
        let stride = n + 1;
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * stride + j] = if old_mid[i] == new_mid[j] {
                    dp[(i + 1) * stride + j + 1] + 1
                } else {
                    dp[(i + 1) * stride + j].max(dp[i * stride + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < m && j < n {
            if old_mid[i] == new_mid[j] {
                diff_lines.push(format!(" {}", old_mid[i]));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + j + 1] {
                diff_lines.push(format!("-{}", old_mid[i]));
                i += 1;
            } else {
                diff_lines.push(format!("+{}", new_mid[j]));
                j += 1;
            }
        }
        while i < m {
            diff_lines.push(format!("-{}", old_mid[i]));
            i += 1;
        }
        while j < n {
            diff_lines.push(format!("+{}", new_mid[j]));
            j += 1;
        }
    } else {
        for line in old_mid {
            diff_lines.push(format!("-{line}"));
        }
        for line in new_mid {
            diff_lines.push(format!("+{line}"));
        }
    }

    for line in &old_lines[old_lines.len() - suffix..ctx_end_old] {
        diff_lines.push(format!(" {line}"));
    }

    let mut out = String::new();
    let mut truncated = false;
    for line in diff_lines {
        let char_len = line.chars().count();
        let cur_len = out.chars().count();
        if cur_len + char_len > max_chars {
            let remaining = max_chars.saturating_sub(cur_len);
            if remaining > 0 {
                out.extend(line.chars().take(remaining));
            }
            truncated = true;
            break;
        }
        out.push_str(&line);
    }
    (out, truncated)
}

struct GitOutput {
    status_code: Option<i32>,
    stdout: Vec<u8>,
}

/// Read-only Git subprocess adapter with bounded timeout and no optional locks.
#[derive(Debug, Clone)]
pub struct LocalWorkspaceGitReader {
    timeout: Duration,
}

impl Default for LocalWorkspaceGitReader {
    fn default() -> Self {
        Self::new(DEFAULT_GIT_TIMEOUT_SECONDS)
    }
}

impl LocalWorkspaceGitReader {
    pub fn new(timeout_seconds: f64) -> Self {
        Self {
            timeout: Duration::from_secs_f64(timeout_seconds.max(0.2)),
        }
    }

    fn run_git(&self, root_path: &str, args: &[&str]) -> Result<GitOutput, WorkspaceFilesError> {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(root_path)
            .args(args)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(|_| {
            WorkspaceFilesError::new(
                "Git executable is unavailable",
                "workspace_git_unavailable",
                503,
            )
        })?;

        let mut stdout_pipe = child.stdout.take();
        let mut stderr_pipe = child.stderr.take();
        let out_handle = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stdout_pipe.take() {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        });
        let err_handle = thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stderr_pipe.take() {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        });

        let deadline = Instant::now() + self.timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = out_handle.join();
                        let _ = err_handle.join();
                        return Err(WorkspaceFilesError::new(
                            "Git command timed out",
                            "workspace_git_timeout",
                            503,
                        ));
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err(WorkspaceFilesError::new(
                        "Git executable is unavailable",
                        "workspace_git_unavailable",
                        503,
                    ));
                }
            }
        };

        let stdout = out_handle.join().unwrap_or_default();
        let _ = err_handle.join();
        Ok(GitOutput {
            status_code: status.code(),
            stdout,
        })
    }

    fn is_git_repo(&self, root_path: &str) -> bool {
        let path = Path::new(root_path);
        if !path.exists() || !path.is_dir() {
            return false;
        }
        matches!(
            self.run_git(root_path, &["rev-parse", "--is-inside-work-tree"]),
            Ok(out) if out.status_code == Some(0) && out.stdout.trim_ascii() == b"true"
        )
    }

    fn read_branch(&self, root_path: &str) -> Option<String> {
        let out = self
            .run_git(root_path, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .ok()?;
        if out.status_code != Some(0) {
            return None;
        }
        let branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if branch.is_empty() {
            None
        } else {
            Some(branch)
        }
    }

    fn read_head_sha(&self, root_path: &str) -> Result<Option<String>, WorkspaceFilesError> {
        let out = self.run_git(
            root_path,
            &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
        )?;
        if out.status_code != Some(0) {
            return Ok(None);
        }
        let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok(if sha.is_empty() { None } else { Some(sha) })
    }

    pub fn probe_root(&self, root_path: &str) -> (bool, Option<String>) {
        if !self.is_git_repo(root_path) {
            return (false, None);
        }
        (true, self.read_branch(root_path))
    }

    pub fn list_worktrees(&self, root_path: &str) -> Vec<GitWorktreeInfo> {
        if !self.is_git_repo(root_path) {
            return Vec::new();
        }
        match self.run_git(root_path, &["worktree", "list", "--porcelain"]) {
            Ok(out) if out.status_code == Some(0) => parse_worktree_list_porcelain(&out.stdout),
            _ => Vec::new(),
        }
    }

    pub fn changes(
        &self,
        root: &WorkspaceRoot,
        max_files: usize,
    ) -> Result<WorkspaceGitRootChanges, WorkspaceFilesError> {
        if !self.is_git_repo(&root.path) {
            return Ok(WorkspaceGitRootChanges {
                root_id: root.root_id.clone(),
                root_label: root.label.clone(),
                kind: root.kind,
                channel_id: root.channel_id.clone(),
                channel_name: root.channel_name.clone(),
                is_git_repo: false,
                branch: None,
                head_sha: None,
                files: Vec::new(),
                truncated: false,
            });
        }

        let branch = self.read_branch(&root.path);
        let head_sha = self.read_head_sha(&root.path)?;

        let status_out = self.run_git(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "status",
                "--porcelain=v1",
                "-z",
                "-uall",
            ],
        )?;
        if status_out.status_code != Some(0) {
            return Err(WorkspaceFilesError::new(
                "Failed to read Git status",
                "workspace_git_failed",
                502,
            ));
        }

        let parsed = parse_porcelain_z(&status_out.stdout);
        let numstat = if head_sha.is_some() {
            let diff_out = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "HEAD",
                    "--numstat",
                    "-z",
                ],
            )?;
            if diff_out.status_code == Some(0) {
                parse_numstat_z(&diff_out.stdout)
            } else {
                HashMap::new()
            }
        } else {
            let cached_out = self.run_git(
                &root.path,
                &[
                    "-c",
                    "core.quotepath=false",
                    "diff",
                    "--cached",
                    "--numstat",
                    "-z",
                ],
            )?;
            let wt_out = self.run_git(
                &root.path,
                &["-c", "core.quotepath=false", "diff", "--numstat", "-z"],
            )?;
            let cached = if cached_out.status_code == Some(0) {
                parse_numstat_z(&cached_out.stdout)
            } else {
                HashMap::new()
            };
            let wt = if wt_out.status_code == Some(0) {
                parse_numstat_z(&wt_out.stdout)
            } else {
                HashMap::new()
            };
            merge_numstat(cached, wt)
        };

        let mut items: Vec<ParsedStatusEntry> = parsed.into_values().collect();
        items.sort_by(|a, b| {
            a.path
                .to_lowercase()
                .cmp(&b.path.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });

        let truncated = items.len() > max_files;
        let files = items
            .into_iter()
            .take(max_files)
            .map(|entry| {
                let (insertions, deletions) =
                    numstat.get(&entry.path).copied().unwrap_or((None, None));
                WorkspaceGitFileChange {
                    path: entry.path,
                    old_path: entry.old_path,
                    status: entry.status,
                    insertions,
                    deletions,
                }
            })
            .collect();

        Ok(WorkspaceGitRootChanges {
            root_id: root.root_id.clone(),
            root_label: root.label.clone(),
            kind: root.kind,
            channel_id: root.channel_id.clone(),
            channel_name: root.channel_name.clone(),
            is_git_repo: true,
            branch,
            head_sha,
            files,
            truncated,
        })
    }

    fn read_head_blob(
        &self,
        root_path: &str,
        rel_path: &str,
        max_bytes: usize,
    ) -> Result<(bool, Vec<u8>, bool), WorkspaceFilesError> {
        let spec = format!("HEAD:{rel_path}");
        let type_out = self.run_git(root_path, &["cat-file", "-t", &spec])?;
        if type_out.status_code != Some(0) || type_out.stdout.trim_ascii() != b"blob" {
            return Ok((false, Vec::new(), false));
        }
        let size_out = self.run_git(root_path, &["cat-file", "-s", &spec])?;
        if size_out.status_code != Some(0) {
            return Ok((false, Vec::new(), false));
        }
        if let Ok(size) = String::from_utf8_lossy(&size_out.stdout)
            .trim()
            .parse::<u64>()
        {
            if size > max_bytes as u64 {
                return Ok((true, Vec::new(), true));
            }
        }
        let show_out = self.run_git(root_path, &["show", &spec])?;
        if show_out.status_code != Some(0) {
            return Ok((false, Vec::new(), false));
        }
        if show_out.stdout.len() > max_bytes {
            let prefix_len = show_out.stdout.len().min(BINARY_SNIFF_BYTES);
            return Ok((true, show_out.stdout[..prefix_len].to_vec(), true));
        }
        Ok((true, show_out.stdout, false))
    }

    fn read_worktree_blob(
        target: &Path,
        max_bytes: usize,
    ) -> Result<(bool, Vec<u8>, bool), WorkspaceFilesError> {
        let meta = match fs::metadata(target) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok((false, Vec::new(), false)),
            Err(err) if err.kind() == ErrorKind::PermissionDenied => {
                return Err(WorkspaceFilesError::permission_denied(
                    "File permission denied",
                ));
            }
            Err(_) => return Ok((false, Vec::new(), false)),
        };
        if !meta.is_file() {
            return Ok((false, Vec::new(), false));
        }

        let file = File::open(target).map_err(|err| {
            if err.kind() == ErrorKind::PermissionDenied {
                WorkspaceFilesError::permission_denied("File permission denied")
            } else {
                WorkspaceFilesError::io_error("File cannot be read")
            }
        })?;
        if meta.len() > max_bytes as u64 {
            let mut prefix = Vec::with_capacity(BINARY_SNIFF_BYTES);
            file.take(BINARY_SNIFF_BYTES as u64)
                .read_to_end(&mut prefix)
                .map_err(|_| WorkspaceFilesError::io_error("File cannot be read"))?;
            return Ok((true, prefix, true));
        }
        let mut raw = Vec::with_capacity(meta.len() as usize);
        file.take((max_bytes as u64) + 1)
            .read_to_end(&mut raw)
            .map_err(|_| WorkspaceFilesError::io_error("File cannot be read"))?;
        if raw.len() > max_bytes {
            let prefix_len = raw.len().min(BINARY_SNIFF_BYTES);
            return Ok((true, raw[..prefix_len].to_vec(), true));
        }
        Ok((true, raw, false))
    }

    pub fn diff(
        &self,
        root: &WorkspaceRoot,
        path: &str,
        max_bytes: usize,
        max_unified_chars: usize,
    ) -> Result<WorkspaceGitDiffResponse, WorkspaceFilesError> {
        let (_root_resolved, target, rel_path) =
            resolve_sandboxed_path(&root.path, path, false, true)?;
        if !self.is_git_repo(&root.path) {
            return Err(WorkspaceFilesError::new(
                "Workspace root is not a Git repository",
                "workspace_not_git_repo",
                422,
            ));
        }

        let language_hint = infer_language_hint(&rel_path).to_string();
        let head_sha = self.read_head_sha(&root.path)?;

        let status_out = self.run_git(
            &root.path,
            &[
                "-c",
                "core.quotepath=false",
                "status",
                "--porcelain=v1",
                "-z",
                "-uall",
            ],
        )?;
        let parsed = if status_out.status_code == Some(0) {
            parse_porcelain_z(&status_out.stdout)
        } else {
            HashMap::new()
        };
        let status_entry = parsed.get(&rel_path);
        let old_path = status_entry.and_then(|entry| entry.old_path.clone());

        let (original_exists, original_bytes, original_truncated) = if head_sha.is_some() {
            let lookup = old_path.as_deref().unwrap_or(&rel_path);
            self.read_head_blob(&root.path, lookup, max_bytes)?
        } else {
            (false, Vec::new(), false)
        };
        let (modified_exists, modified_bytes, modified_truncated) =
            Self::read_worktree_blob(&target, max_bytes)?;

        if !original_exists && !modified_exists {
            if target.exists() && target.is_dir() {
                return Err(WorkspaceFilesError::new(
                    "Target path is not a regular file",
                    "workspace_not_a_file",
                    422,
                ));
            }
            return Err(WorkspaceFilesError::not_found(
                "File not found in HEAD or working tree",
            ));
        }

        let status = if let Some(entry) = status_entry {
            entry.status
        } else if !original_exists && modified_exists {
            WorkspaceGitFileStatus::Added
        } else if original_exists && !modified_exists {
            WorkspaceGitFileStatus::Deleted
        } else {
            WorkspaceGitFileStatus::Modified
        };

        let truncated = original_truncated || modified_truncated;
        let is_binary = (original_exists && detect_binary(&original_bytes, original_truncated))
            || (modified_exists && detect_binary(&modified_bytes, modified_truncated));

        if is_binary || truncated {
            return Ok(WorkspaceGitDiffResponse {
                root_id: root.root_id.clone(),
                path: rel_path,
                old_path,
                status,
                language_hint,
                original_exists,
                modified_exists,
                original_content: String::new(),
                modified_content: String::new(),
                is_binary,
                truncated,
                unified_diff: String::new(),
            });
        }

        let original_content = if original_exists {
            String::from_utf8(original_bytes).expect("detect_binary verified UTF-8")
        } else {
            String::new()
        };
        let modified_content = if modified_exists {
            String::from_utf8(modified_bytes).expect("detect_binary verified UTF-8")
        } else {
            String::new()
        };
        let (unified_diff, diff_truncated) = build_unified_diff(
            &rel_path,
            old_path.as_deref(),
            original_exists,
            modified_exists,
            &original_content,
            &modified_content,
            max_unified_chars,
        );

        Ok(WorkspaceGitDiffResponse {
            root_id: root.root_id.clone(),
            path: rel_path,
            old_path,
            status,
            language_hint,
            original_exists,
            modified_exists,
            original_content,
            modified_content,
            is_binary: false,
            truncated: diff_truncated,
            unified_diff,
        })
    }
}
