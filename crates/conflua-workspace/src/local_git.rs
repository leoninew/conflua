use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::worktree::normalize_workspace_identity;

use crate::dto::{
    WorkspaceGitDiffResponse, WorkspaceGitFileChange, WorkspaceGitInProgressOp,
    WorkspaceGitRootChanges,
};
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
    pub index_status: char,
    pub worktree_status: char,
    pub staged: bool,
    pub unstaged: bool,
    pub conflicted: bool,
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

pub(crate) fn normalize_git_path(raw: &str) -> String {
    raw.replace('\\', "/").trim_start_matches('/').to_string()
}

pub(crate) fn is_git_internal_path(path: &str) -> bool {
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
        let conflicted = matches!(
            (index_code, worktree_code),
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D')
        );
        let staged = !conflicted && index_code != '.' && index_code != '?' && index_code != ' ';
        let unstaged = !conflicted && worktree_code != '.' && worktree_code != ' ';
        entries.insert(
            path.clone(),
            ParsedStatusEntry {
                path,
                old_path,
                status,
                index_status: index_code,
                worktree_status: worktree_code,
                staged,
                unstaged,
                conflicted,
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

pub(crate) fn count_text_lines(text: &str) -> i64 {
    split_lines_keep_ends(text).len() as i64
}

fn split_lines_keep_ends(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                lines.push(&text[start..=i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    lines.push(&text[start..=i + 1]);
                    i += 2;
                } else {
                    lines.push(&text[start..=i]);
                    i += 1;
                }
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

#[derive(Debug, Clone, Copy)]
enum DiffOp {
    Eq(usize),
    Del(usize),
    Ins(usize),
}

fn format_range_unified(start: usize, stop: usize) -> String {
    let mut beginning = start + 1;
    let length = stop.saturating_sub(start);
    if length == 1 {
        return beginning.to_string();
    }
    if length == 0 {
        beginning = beginning.saturating_sub(1);
    }
    format!("{beginning},{length}")
}

/// Build a bounded multi-hunk unified diff (3-line context) between two text blobs.
pub(crate) fn build_unified_diff(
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

    let mut ops: Vec<DiffOp> = Vec::with_capacity(old_lines.len() + new_lines.len());
    for idx in 0..prefix {
        ops.push(DiffOp::Eq(idx));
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
                ops.push(DiffOp::Eq(prefix + i));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * stride + j] >= dp[i * stride + j + 1] {
                ops.push(DiffOp::Del(prefix + i));
                i += 1;
            } else {
                ops.push(DiffOp::Ins(prefix + j));
                j += 1;
            }
        }
        while i < m {
            ops.push(DiffOp::Del(prefix + i));
            i += 1;
        }
        while j < n {
            ops.push(DiffOp::Ins(prefix + j));
            j += 1;
        }
    } else {
        for i in 0..old_mid.len() {
            ops.push(DiffOp::Del(prefix + i));
        }
        for j in 0..new_mid.len() {
            ops.push(DiffOp::Ins(prefix + j));
        }
    }

    let old_suffix_start = old_lines.len() - suffix;
    for k in 0..suffix {
        ops.push(DiffOp::Eq(old_suffix_start + k));
    }

    // Group changed operations into standard unified diff hunks separated by > 2*CONTEXT lines.
    const CONTEXT: usize = 3;
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for (idx, op) in ops.iter().enumerate() {
        if matches!(op, DiffOp::Eq(_)) {
            continue;
        }
        let start = idx.saturating_sub(CONTEXT);
        let end = (idx + 1 + CONTEXT).min(ops.len());
        if let Some((_, last_end)) = hunks.last_mut() {
            if start <= *last_end {
                *last_end = (*last_end).max(end);
                continue;
            }
        }
        hunks.push((start, end));
    }

    if hunks.is_empty() {
        return (String::new(), false);
    }

    let mut diff_lines: Vec<String> = Vec::new();
    diff_lines.push(format!("--- {from_name}\n"));
    diff_lines.push(format!("+++ {to_name}\n"));

    // Track cumulative (old_pos, new_pos) before each op so empty-side ranges align with difflib.
    let mut old_pos_before = Vec::with_capacity(ops.len() + 1);
    let mut new_pos_before = Vec::with_capacity(ops.len() + 1);
    let (mut cur_old, mut cur_new) = (0usize, 0usize);
    for op in &ops {
        old_pos_before.push(cur_old);
        new_pos_before.push(cur_new);
        match op {
            DiffOp::Eq(_) => {
                cur_old += 1;
                cur_new += 1;
            }
            DiffOp::Del(_) => cur_old += 1,
            DiffOp::Ins(_) => cur_new += 1,
        }
    }
    old_pos_before.push(cur_old);
    new_pos_before.push(cur_new);

    for (h_start, h_end) in hunks {
        let old_range = format_range_unified(old_pos_before[h_start], old_pos_before[h_end]);
        let new_range = format_range_unified(new_pos_before[h_start], new_pos_before[h_end]);
        diff_lines.push(format!("@@ -{old_range} +{new_range} @@\n"));
        for op in &ops[h_start..h_end] {
            match *op {
                DiffOp::Eq(oi) => diff_lines.push(format!(" {}", old_lines[oi])),
                DiffOp::Del(oi) => diff_lines.push(format!("-{}", old_lines[oi])),
                DiffOp::Ins(ni) => diff_lines.push(format!("+{}", new_lines[ni])),
            }
        }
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

pub(crate) struct ParsedPorcelainV2 {
    pub(crate) branch: Option<String>,
    pub(crate) head_sha: Option<String>,
    pub(crate) upstream: Option<String>,
    pub(crate) ahead: usize,
    pub(crate) behind: usize,
    pub(crate) entries: HashMap<String, ParsedStatusEntry>,
}

fn parse_branch_ab(raw: &str) -> (usize, usize) {
    let mut ahead = 0usize;
    let mut behind = 0usize;
    for token in raw.split_whitespace() {
        if let Some(num) = token.strip_prefix('+') {
            if let Ok(val) = num.parse::<usize>() {
                ahead = val;
            }
        } else if let Some(num) = token.strip_prefix('-') {
            if let Ok(val) = num.parse::<usize>() {
                behind = val;
            }
        }
    }
    (ahead, behind)
}

/// Parse `git status --porcelain=v2 --branch -z -uall` extracting branch, upstream, ahead/behind,
/// HEAD SHA, and changed files (including staged/unstaged/conflicted flags) in one call.
pub(crate) fn parse_porcelain_v2_z(payload: &[u8]) -> ParsedPorcelainV2 {
    let tokens: Vec<&[u8]> = payload.split(|&b| b == 0).collect();
    let mut branch: Option<String> = None;
    let mut head_sha: Option<String> = None;
    let mut upstream: Option<String> = None;
    let mut ahead = 0usize;
    let mut behind = 0usize;
    let mut entries = HashMap::new();
    let mut index = 0usize;

    while index < tokens.len() {
        let raw_entry = tokens[index];
        index += 1;
        if raw_entry.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(raw_entry);
        if let Some(rest) = text.strip_prefix("# ") {
            if let Some(oid) = rest.strip_prefix("branch.oid ") {
                let trimmed = oid.trim();
                if !trimmed.is_empty() && trimmed != "(initial)" {
                    head_sha = Some(trimmed.to_string());
                }
            } else if let Some(head) = rest.strip_prefix("branch.head ") {
                let trimmed = head.trim();
                if !trimmed.is_empty() && trimmed != "(detached)" {
                    branch = Some(trimmed.to_string());
                }
            } else if let Some(up) = rest.strip_prefix("branch.upstream ") {
                let trimmed = up.trim();
                if !trimmed.is_empty() {
                    upstream = Some(trimmed.to_string());
                }
            } else if let Some(ab) = rest.strip_prefix("branch.ab ") {
                let (a, b) = parse_branch_ab(ab.trim());
                ahead = a;
                behind = b;
            }
            continue;
        }
        if let Some(rest) = text.strip_prefix("? ") {
            let path = normalize_git_path(rest);
            if !path.is_empty() && !is_git_internal_path(&path) {
                entries.insert(
                    path.clone(),
                    ParsedStatusEntry {
                        path,
                        old_path: None,
                        status: WorkspaceGitFileStatus::Untracked,
                        index_status: '?',
                        worktree_status: '?',
                        staged: false,
                        unstaged: true,
                        conflicted: false,
                    },
                );
            }
            continue;
        }
        if text.starts_with("1 ") {
            let mut parts = text.splitn(9, ' ');
            let _tag = parts.next();
            let Some(xy) = parts.next() else {
                continue;
            };
            let Some(raw_path) = parts.nth(6) else {
                continue;
            };
            let mut xy_chars = xy.chars();
            let (Some(ix), Some(wt)) = (xy_chars.next(), xy_chars.next()) else {
                continue;
            };
            let path = normalize_git_path(raw_path);
            if path.is_empty() || is_git_internal_path(&path) {
                continue;
            }
            entries.insert(
                path.clone(),
                ParsedStatusEntry {
                    path,
                    old_path: None,
                    status: collapse_status(ix, wt),
                    index_status: ix,
                    worktree_status: wt,
                    staged: ix != '.' && ix != '?',
                    unstaged: wt != '.',
                    conflicted: false,
                },
            );
            continue;
        }
        if text.starts_with("2 ") {
            let mut parts = text.splitn(10, ' ');
            let _tag = parts.next();
            let Some(xy) = parts.next() else {
                continue;
            };
            let Some(raw_path) = parts.nth(7) else {
                continue;
            };
            let mut old_path = None;
            if index < tokens.len() {
                let raw_old = tokens[index];
                index += 1;
                if !raw_old.is_empty() {
                    let norm_old = normalize_git_path(&String::from_utf8_lossy(raw_old));
                    if !norm_old.is_empty() && !is_git_internal_path(&norm_old) {
                        old_path = Some(norm_old);
                    }
                }
            }
            let mut xy_chars = xy.chars();
            let (Some(ix), Some(wt)) = (xy_chars.next(), xy_chars.next()) else {
                continue;
            };
            let path = normalize_git_path(raw_path);
            if path.is_empty() || is_git_internal_path(&path) {
                continue;
            }
            entries.insert(
                path.clone(),
                ParsedStatusEntry {
                    path,
                    old_path,
                    status: collapse_status(ix, wt),
                    index_status: ix,
                    worktree_status: wt,
                    staged: ix != '.' && ix != '?',
                    unstaged: wt != '.',
                    conflicted: false,
                },
            );
            continue;
        }
        if text.starts_with("u ") {
            let mut parts = text.splitn(11, ' ');
            let _tag = parts.next();
            let Some(xy) = parts.next() else {
                continue;
            };
            let Some(raw_path) = parts.nth(8) else {
                continue;
            };
            let mut xy_chars = xy.chars();
            let (Some(ix), Some(wt)) = (xy_chars.next(), xy_chars.next()) else {
                continue;
            };
            let path = normalize_git_path(raw_path);
            if path.is_empty() || is_git_internal_path(&path) {
                continue;
            }
            entries.insert(
                path.clone(),
                ParsedStatusEntry {
                    path,
                    old_path: None,
                    status: WorkspaceGitFileStatus::Unmerged,
                    index_status: ix,
                    worktree_status: wt,
                    staged: false,
                    unstaged: false,
                    conflicted: true,
                },
            );
        }
    }

    ParsedPorcelainV2 {
        branch,
        head_sha,
        upstream,
        ahead,
        behind,
        entries,
    }
}

pub(crate) struct GitOutput {
    pub(crate) status_code: Option<i32>,
    pub(crate) stdout: Vec<u8>,
    #[allow(dead_code)]
    pub(crate) stderr: Vec<u8>,
}

/// Default TTL (seconds) for caching `git worktree list --porcelain` output per workspace root.
pub const DEFAULT_WORKTREE_CACHE_TTL_SECONDS: u64 = 4;
const MAX_WORKTREE_CACHE_ENTRIES: usize = 256;

#[derive(Debug, Clone)]
struct CachedWorktrees {
    worktrees: Vec<GitWorktreeInfo>,
    cached_at: Instant,
}

/// Read-only Git subprocess adapter with bounded timeout, worktree TTL cache, and no optional locks.
#[derive(Debug, Clone)]
pub struct LocalWorkspaceGitReader {
    timeout: Duration,
    worktree_cache_ttl: Duration,
    worktree_cache: Arc<Mutex<HashMap<String, CachedWorktrees>>>,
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
            worktree_cache_ttl: Duration::from_secs(DEFAULT_WORKTREE_CACHE_TTL_SECONDS),
            worktree_cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_worktree_cache_ttl(mut self, ttl: Duration) -> Self {
        self.worktree_cache_ttl = ttl;
        self
    }

    pub fn clear_worktree_cache(&self) {
        if let Ok(mut guard) = self.worktree_cache.lock() {
            guard.clear();
        }
    }

    pub(crate) fn run_git_with_options(
        &self,
        root_path: &str,
        args: &[&str],
        timeout: Duration,
        stdin_bytes: Option<&[u8]>,
        optional_locks: bool,
    ) -> Result<GitOutput, WorkspaceFilesError> {
        self.run_git_with_env(root_path, args, timeout, stdin_bytes, optional_locks, &[])
    }

    pub(crate) fn run_git_with_env(
        &self,
        root_path: &str,
        args: &[&str],
        timeout: Duration,
        stdin_bytes: Option<&[u8]>,
        optional_locks: bool,
        extra_envs: &[(&str, &str)],
    ) -> Result<GitOutput, WorkspaceFilesError> {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(root_path)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(if stdin_bytes.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if optional_locks {
            cmd.env("GIT_OPTIONAL_LOCKS", "0");
        }
        for (key, value) in extra_envs {
            cmd.env(key, value);
        }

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

        let stdin_handle = if let Some(payload) = stdin_bytes {
            let mut stdin_pipe = child.stdin.take();
            let owned = payload.to_vec();
            Some(thread::spawn(move || {
                if let Some(mut pipe) = stdin_pipe.take() {
                    let _ = pipe.write_all(&owned);
                }
            }))
        } else {
            None
        };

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

        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        if let Some(handle) = stdin_handle {
                            let _ = handle.join();
                        }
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
                    if let Some(handle) = stdin_handle {
                        let _ = handle.join();
                    }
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

        if let Some(handle) = stdin_handle {
            let _ = handle.join();
        }
        let stdout = out_handle.join().unwrap_or_default();
        let stderr = err_handle.join().unwrap_or_default();
        Ok(GitOutput {
            status_code: status.code(),
            stdout,
            stderr,
        })
    }

    pub(crate) fn run_git(
        &self,
        root_path: &str,
        args: &[&str],
    ) -> Result<GitOutput, WorkspaceFilesError> {
        self.run_git_with_options(root_path, args, self.timeout, None, true)
    }

    pub(crate) fn ensure_git_repo(&self, root_path: &str) -> Result<(), WorkspaceFilesError> {
        let path = Path::new(root_path);
        if !path.exists() || !path.is_dir() {
            return Err(WorkspaceFilesError::root_unavailable(
                "Workspace root directory is unavailable",
            ));
        }
        if !self.is_git_repo(root_path) {
            return Err(WorkspaceFilesError::not_git_repo(
                "Workspace root is not a Git repository",
            ));
        }
        Ok(())
    }

    fn resolve_git_path_arg(
        &self,
        root_path: &str,
        rev_parse_flag: &str,
    ) -> Result<PathBuf, WorkspaceFilesError> {
        let out = self.run_git(root_path, &["rev-parse", rev_parse_flag])?;
        if out.status_code != Some(0) {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to resolve Git directory",
            ));
        }
        let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if raw.is_empty() {
            return Err(WorkspaceFilesError::git_failed(
                "Failed to resolve Git directory",
            ));
        }
        let candidate = PathBuf::from(&raw);
        let resolved = if candidate.is_absolute() {
            candidate
        } else {
            Path::new(root_path).join(candidate)
        };
        Ok(resolved)
    }

    pub(crate) fn resolve_git_dir(&self, root_path: &str) -> Result<PathBuf, WorkspaceFilesError> {
        self.resolve_git_path_arg(root_path, "--git-dir")
    }

    pub(crate) fn resolve_git_common_dir(
        &self,
        root_path: &str,
    ) -> Result<PathBuf, WorkspaceFilesError> {
        self.resolve_git_path_arg(root_path, "--git-common-dir")
    }

    pub(crate) fn detect_in_progress_op(
        &self,
        root_path: &str,
    ) -> Result<Option<WorkspaceGitInProgressOp>, WorkspaceFilesError> {
        let git_dir = self.resolve_git_dir(root_path)?;
        if git_dir.join("rebase-merge").is_dir() || git_dir.join("rebase-apply").is_dir() {
            return Ok(Some(WorkspaceGitInProgressOp::Rebase));
        }
        if git_dir.join("MERGE_HEAD").exists() {
            return Ok(Some(WorkspaceGitInProgressOp::Merge));
        }
        if git_dir.join("CHERRY_PICK_HEAD").exists() {
            return Ok(Some(WorkspaceGitInProgressOp::CherryPick));
        }
        if git_dir.join("REVERT_HEAD").exists() {
            return Ok(Some(WorkspaceGitInProgressOp::Revert));
        }
        Ok(None)
    }

    pub(crate) fn is_git_repo(&self, root_path: &str) -> bool {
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

    pub(crate) fn read_head_sha(
        &self,
        root_path: &str,
    ) -> Result<Option<String>, WorkspaceFilesError> {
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
        let path = Path::new(root_path);
        if !path.is_dir() {
            return Vec::new();
        }
        let cache_key = normalize_workspace_identity(root_path);
        let now = Instant::now();
        if !self.worktree_cache_ttl.is_zero() {
            let guard = self
                .worktree_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = guard.get(&cache_key) {
                if now.saturating_duration_since(entry.cached_at) < self.worktree_cache_ttl {
                    return entry.worktrees.clone();
                }
            }
        }

        let worktrees = match self.run_git(root_path, &["worktree", "list", "--porcelain"]) {
            Ok(out) if out.status_code == Some(0) => parse_worktree_list_porcelain(&out.stdout),
            _ => Vec::new(),
        };

        if !self.worktree_cache_ttl.is_zero() {
            let mut guard = self
                .worktree_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if !guard.contains_key(&cache_key) && guard.len() >= MAX_WORKTREE_CACHE_ENTRIES {
                let ttl = self.worktree_cache_ttl;
                guard.retain(|_, v| now.saturating_duration_since(v.cached_at) < ttl);
                if guard.len() >= MAX_WORKTREE_CACHE_ENTRIES {
                    if let Some(evict) = guard.keys().next().cloned() {
                        guard.remove(&evict);
                    }
                }
            }
            guard.insert(
                cache_key,
                CachedWorktrees {
                    worktrees: worktrees.clone(),
                    cached_at: now,
                },
            );
        }
        worktrees
    }

    pub fn changes(
        &self,
        root: &WorkspaceRoot,
        max_files: usize,
    ) -> Result<WorkspaceGitRootChanges, WorkspaceFilesError> {
        let root_dir = Path::new(&root.path);
        if !root_dir.is_dir() {
            return Ok(WorkspaceGitRootChanges {
                root_id: root.root_id.clone(),
                root_label: root.label.clone(),
                kind: root.kind,
                channel_id: root.channel_id.clone(),
                channel_name: root.channel_name.clone(),
                is_git_repo: false,
                branch: None,
                head_sha: None,
                upstream: None,
                ahead: 0,
                behind: 0,
                in_progress_op: None,
                staged_count: 0,
                unstaged_count: 0,
                conflicted_count: 0,
                busy_agents: Vec::new(),
                files: Vec::new(),
                truncated: false,
            });
        }

        // Single porcelain=v2 --branch call replaces separate rev-parse, symbolic-ref, head-sha, and status calls.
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
            let stderr_lower = String::from_utf8_lossy(&status_out.stderr).to_ascii_lowercase();
            if stderr_lower.contains("not a git repository")
                || stderr_lower.contains("must be run in a work tree")
                || stderr_lower.contains("bare repository")
                || !self.is_git_repo(&root.path)
            {
                return Ok(WorkspaceGitRootChanges {
                    root_id: root.root_id.clone(),
                    root_label: root.label.clone(),
                    kind: root.kind,
                    channel_id: root.channel_id.clone(),
                    channel_name: root.channel_name.clone(),
                    is_git_repo: false,
                    branch: None,
                    head_sha: None,
                    upstream: None,
                    ahead: 0,
                    behind: 0,
                    in_progress_op: None,
                    staged_count: 0,
                    unstaged_count: 0,
                    conflicted_count: 0,
                    busy_agents: Vec::new(),
                    files: Vec::new(),
                    truncated: false,
                });
            }
            return Err(WorkspaceFilesError::new(
                "Failed to read Git status",
                "workspace_git_failed",
                502,
            ));
        }

        let in_progress_op = self.detect_in_progress_op(&root.path)?;
        let ParsedPorcelainV2 {
            branch,
            head_sha,
            upstream,
            ahead,
            behind,
            entries: parsed,
        } = parse_porcelain_v2_z(&status_out.stdout);

        let has_tracked_changes = parsed
            .values()
            .any(|entry| entry.status != WorkspaceGitFileStatus::Untracked);
        let numstat = if !has_tracked_changes {
            HashMap::new()
        } else if head_sha.is_some() {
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

        let mut staged_count = 0usize;
        let mut unstaged_count = 0usize;
        let mut conflicted_count = 0usize;
        for entry in &items {
            if entry.staged {
                staged_count += 1;
            }
            if entry.unstaged {
                unstaged_count += 1;
            }
            if entry.conflicted {
                conflicted_count += 1;
            }
        }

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
                    index_status: entry.index_status.to_string(),
                    worktree_status: entry.worktree_status.to_string(),
                    staged: entry.staged,
                    unstaged: entry.unstaged,
                    conflicted: entry.conflicted,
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
            upstream,
            ahead,
            behind,
            in_progress_op,
            staged_count,
            unstaged_count,
            conflicted_count,
            busy_agents: Vec::new(),
            files,
            truncated,
        })
    }

    pub(crate) fn read_rev_blob_with_size(
        &self,
        root_path: &str,
        rev: &str,
        rel_path: &str,
        max_bytes: usize,
    ) -> Result<Option<(Vec<u8>, u64, bool)>, WorkspaceFilesError> {
        let spec = format!("{rev}:{rel_path}");
        let type_out = self.run_git(root_path, &["cat-file", "-t", &spec])?;
        if type_out.status_code != Some(0) || type_out.stdout.trim_ascii() != b"blob" {
            return Ok(None);
        }
        let size_out = self.run_git(root_path, &["cat-file", "-s", &spec])?;
        if size_out.status_code != Some(0) {
            return Ok(None);
        }
        let parsed_size = String::from_utf8_lossy(&size_out.stdout)
            .trim()
            .parse::<u64>()
            .ok();
        if let Some(size) = parsed_size {
            if size > max_bytes as u64 {
                return Ok(Some((Vec::new(), size, true)));
            }
        }
        let show_out = self.run_git(root_path, &["show", &spec])?;
        if show_out.status_code != Some(0) {
            return Ok(None);
        }
        let actual_size = parsed_size.unwrap_or(show_out.stdout.len() as u64);
        if show_out.stdout.len() > max_bytes {
            let prefix_len = show_out.stdout.len().min(BINARY_SNIFF_BYTES);
            return Ok(Some((
                show_out.stdout[..prefix_len].to_vec(),
                actual_size.max(show_out.stdout.len() as u64),
                true,
            )));
        }
        Ok(Some((show_out.stdout, actual_size, false)))
    }

    pub(crate) fn read_rev_blob(
        &self,
        root_path: &str,
        rev: &str,
        rel_path: &str,
        max_bytes: usize,
    ) -> Result<(bool, Vec<u8>, bool), WorkspaceFilesError> {
        match self.read_rev_blob_with_size(root_path, rev, rel_path, max_bytes)? {
            Some((bytes, _size, truncated)) => Ok((true, bytes, truncated)),
            None => Ok((false, Vec::new(), false)),
        }
    }

    fn read_head_blob(
        &self,
        root_path: &str,
        rel_path: &str,
        max_bytes: usize,
    ) -> Result<(bool, Vec<u8>, bool), WorkspaceFilesError> {
        self.read_rev_blob(root_path, "HEAD", rel_path, max_bytes)
    }

    pub(crate) fn read_worktree_blob(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_lines_handles_lf_crlf_and_cr() {
        assert_eq!(
            split_lines_keep_ends("a\nb\r\nc\rd"),
            vec!["a\n", "b\r\n", "c\r", "d"]
        );
        assert!(split_lines_keep_ends("").is_empty());
    }

    #[test]
    fn unified_diff_splits_distant_edits_into_multiple_hunks_and_merges_close_edits() {
        let mut orig: Vec<String> = (1..=20).map(|i| format!("line-{i}\n")).collect();
        let mut modi = orig.clone();
        modi[0] = "line-1-edited\n".into();
        modi[19] = "line-20-edited\n".into();

        let (diff, truncated) = build_unified_diff(
            "demo.txt",
            None,
            true,
            true,
            &orig.join(""),
            &modi.join(""),
            65536,
        );
        assert!(!truncated);
        let hunk_count = diff.lines().filter(|l| l.starts_with("@@ ")).count();
        assert_eq!(hunk_count, 2, "expected 2 hunks, got:\n{diff}");
        assert!(
            !diff.contains("line-10"),
            "unchanged middle must be omitted"
        );

        // Close edits separated by 5 unchanged lines (<= 2*3) merge into 1 hunk.
        orig = (1..=10).map(|i| format!("line-{i}\n")).collect();
        let mut close = orig.clone();
        close[0] = "line-1-a\n".into();
        close[6] = "line-7-b\n".into();
        let (close_diff, _) = build_unified_diff(
            "demo.txt",
            None,
            true,
            true,
            &orig.join(""),
            &close.join(""),
            65536,
        );
        let close_hunks = close_diff.lines().filter(|l| l.starts_with("@@ ")).count();
        assert_eq!(close_hunks, 1, "expected 1 merged hunk, got:\n{close_diff}");

        // CR-only line endings diff per-line instead of whole file as one line.
        let (cr_diff, _) = build_unified_diff(
            "cr.txt",
            None,
            true,
            true,
            "one\rtwo\rthree\r",
            "one\rTWO\rthree\r",
            65536,
        );
        assert!(cr_diff.contains("-two\r"));
        assert!(cr_diff.contains("+TWO\r"));
        assert!(!cr_diff.contains("-one\r"));
    }

    #[test]
    fn parse_porcelain_v2_z_extracts_branch_head_and_all_change_kinds() {
        let payload = concat!(
            "# branch.oid 0123456789abcdef0123456789abcdef01234567\0",
            "# branch.head feat/perf\0",
            "# branch.upstream origin/feat/perf\0",
            "# branch.ab +3 -2\0",
            "1 MM N... 100644 100644 100644 aaaa bbbb src/main file.rs\0",
            "2 R. N... 100644 100644 100644 aaaa bbbb R100 new name.rs\0old name.rs\0",
            "u UU N... 100644 100644 100644 100644 aaaa bbbb cccc conflict.rs\0",
            "? untracked.txt\0",
        );
        let parsed = parse_porcelain_v2_z(payload.as_bytes());
        assert_eq!(parsed.branch.as_deref(), Some("feat/perf"));
        assert_eq!(parsed.upstream.as_deref(), Some("origin/feat/perf"));
        assert_eq!(parsed.ahead, 3);
        assert_eq!(parsed.behind, 2);
        assert_eq!(
            parsed.head_sha.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(parsed.entries.len(), 4);
        let main_file = &parsed.entries["src/main file.rs"];
        assert_eq!(main_file.status, WorkspaceGitFileStatus::Modified);
        assert_eq!(main_file.index_status, 'M');
        assert_eq!(main_file.worktree_status, 'M');
        assert!(main_file.staged && main_file.unstaged && !main_file.conflicted);

        let renamed = &parsed.entries["new name.rs"];
        assert_eq!(renamed.status, WorkspaceGitFileStatus::Renamed);
        assert_eq!(renamed.old_path.as_deref(), Some("old name.rs"));
        assert_eq!(renamed.index_status, 'R');
        assert_eq!(renamed.worktree_status, '.');
        assert!(renamed.staged && !renamed.unstaged && !renamed.conflicted);

        let conflict = &parsed.entries["conflict.rs"];
        assert_eq!(conflict.status, WorkspaceGitFileStatus::Unmerged);
        assert_eq!(conflict.index_status, 'U');
        assert_eq!(conflict.worktree_status, 'U');
        assert!(!conflict.staged && !conflict.unstaged && conflict.conflicted);

        let untracked = &parsed.entries["untracked.txt"];
        assert_eq!(untracked.status, WorkspaceGitFileStatus::Untracked);
        assert_eq!(untracked.index_status, '?');
        assert_eq!(untracked.worktree_status, '?');
        assert!(!untracked.staged && untracked.unstaged && !untracked.conflicted);

        let unborn = parse_porcelain_v2_z(b"# branch.oid (initial)\0# branch.head (detached)\0");
        assert_eq!(unborn.head_sha, None);
        assert_eq!(unborn.branch, None);
        assert_eq!(unborn.upstream, None);
        assert_eq!(unborn.ahead, 0);
        assert_eq!(unborn.behind, 0);
        assert!(unborn.entries.is_empty());
    }
}
