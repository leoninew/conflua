//! Git worktree domain rules and subprocess driver aligned with
//! `src/conflua/domain/rooms/worktrees.py` and `src/conflua/infrastructure/git/worktrees.py`.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use conflua_domain::domain_error::DomainError;
use serde::{Deserialize, Serialize};

pub const WORKTREE_NAME_MAX_LENGTH: usize = 48;
pub const GIT_WORKTREE_TIMEOUT_SECONDS: f64 = 30.0;

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn is_windows_reserved(name: &str) -> bool {
    WINDOWS_RESERVED_NAMES.contains(&name)
}

fn is_valid_worktree_name_shape(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes.len() > WORKTREE_NAME_MAX_LENGTH {
        return false;
    }
    let is_alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !is_alnum(bytes[0]) || !is_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    bytes.iter().all(|&b| is_alnum(b) || b == b'-' || b == b'_')
}

/// Validate and normalize an explicit worktree short name (`1..=48` ASCII `[a-z0-9_-]`).
pub fn normalize_worktree_name(value: &str) -> Result<String, DomainError> {
    let normalized = value.trim().to_ascii_lowercase();
    if is_windows_reserved(&normalized) {
        return Err(DomainError::invalid_input(
            "worktree_name_invalid",
            "Worktree 短名不能使用 Windows 保留设备名（如 CON、NUL、AUX、PRN）",
        ));
    }
    if !is_valid_worktree_name_shape(&normalized) {
        return Err(DomainError::invalid_input(
            "worktree_name_invalid",
            "Worktree 短名仅支持 1–48 位英文字母、数字、连字符和下划线，且须以字母或数字开头和结尾",
        ));
    }
    Ok(normalized)
}

pub(crate) fn normalize_git_ref_name(
    value: &str,
    message: &'static str,
    code: &'static str,
) -> Result<String, DomainError> {
    let reference = value.trim();
    let has_forbidden = reference.chars().any(|ch| {
        let cp = ch as u32;
        cp <= 0x1f
            || cp == 0x7f
            || ch.is_whitespace()
            || matches!(ch, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    });
    if reference.is_empty()
        || reference == "@"
        || reference.starts_with('/')
        || reference.starts_with('.')
        || reference.starts_with('-')
        || reference.ends_with('/')
        || reference.ends_with('.')
        || reference.contains("//")
        || reference.contains("..")
        || reference.contains("@{")
        || has_forbidden
    {
        return Err(DomainError::invalid_input(code, message));
    }
    for component in reference.split('/') {
        if component.is_empty()
            || component.starts_with('.')
            || component.ends_with('.')
            || component.ends_with(".lock")
        {
            return Err(DomainError::invalid_input(code, message));
        }
    }
    Ok(reference.to_string())
}

pub fn normalize_worktree_branch_name(value: &str) -> Result<String, DomainError> {
    normalize_git_ref_name(
        value,
        "Worktree 分支名不符合 Git 分支命名规范",
        "worktree_branch_invalid",
    )
}

pub fn normalize_worktree_base_branch(value: &str) -> Result<String, DomainError> {
    normalize_git_ref_name(
        value,
        "基准分支或引用不符合 Git 命名规范",
        "worktree_base_branch_invalid",
    )
}

fn utc_mmdd(now: SystemTime) -> String {
    let secs = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let days = (secs / 86_400) as i64;
    // Howard Hinnant's civil-from-days algorithm (UTC).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{month:02}{day:02}")
}

/// Derive a default worktree slug from a channel name (with `wt-MMDD-1` fallback for non-ASCII names).
pub fn derive_worktree_slug(channel_name: &str) -> String {
    derive_worktree_slug_at(channel_name, SystemTime::now())
}

pub fn derive_worktree_slug_at(channel_name: &str, now: SystemTime) -> String {
    let lower = channel_name.to_ascii_lowercase();
    let mut tokens: Vec<&str> = Vec::new();
    let mut start: Option<usize> = None;
    for (idx, b) in lower.bytes().enumerate() {
        let is_token = b.is_ascii_lowercase() || b.is_ascii_digit();
        if is_token {
            if start.is_none() {
                start = Some(idx);
            }
        } else if let Some(s) = start.take() {
            tokens.push(&lower[s..idx]);
        }
    }
    if let Some(s) = start {
        tokens.push(&lower[s..]);
    }
    let joined_full = tokens.join("-");
    let truncated = if joined_full.len() > WORKTREE_NAME_MAX_LENGTH {
        &joined_full[..WORKTREE_NAME_MAX_LENGTH]
    } else {
        joined_full.as_str()
    };
    let joined = truncated.trim_end_matches(['-', '_']);
    if !joined.is_empty() && !is_windows_reserved(joined) && is_valid_worktree_name_shape(joined) {
        return joined.to_string();
    }
    format!("wt-{}-1", utc_mmdd(now))
}

/// Generate candidate slugs (`base`, `base-2`, ..., `base-99`), keeping length <= 48.
pub fn candidate_worktree_slugs(base_slug: &str, max_attempts: usize) -> Vec<String> {
    let mut out = Vec::with_capacity(max_attempts.max(1));
    out.push(base_slug.to_string());
    let prefix = if base_slug.len() == 9
        && base_slug.starts_with("wt-")
        && base_slug.ends_with("-1")
        && base_slug.as_bytes()[3..7]
            .iter()
            .all(|b| b.is_ascii_digit())
    {
        &base_slug[..7]
    } else {
        base_slug
    };
    for index in 2..=max_attempts {
        let suffix = format!("-{index}");
        let max_head = WORKTREE_NAME_MAX_LENGTH.saturating_sub(suffix.len());
        let raw_head = if prefix.len() > max_head {
            &prefix[..max_head]
        } else {
            prefix
        };
        let head = raw_head.trim_end_matches(['-', '_']);
        let head = if head.is_empty() { "wt" } else { head };
        out.push(format!("{head}{suffix}"));
    }
    out
}

fn has_windows_drive(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn normalize_slashes_and_dots(raw: &str, is_windows: bool) -> Result<String, DomainError> {
    if is_windows {
        let replaced = raw.replace('\\', "/");
        let bytes = replaced.as_bytes();
        if bytes.len() < 3 || bytes[2] != b'/' {
            return Err(DomainError::invalid_input(
                "workspace_path_not_absolute",
                "请输入工作目录的绝对路径",
            ));
        }
        let drive = &replaced[..2];
        let rest = &replaced[3..];
        let mut parts: Vec<&str> = Vec::new();
        for seg in rest.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                other => parts.push(other),
            }
        }
        if parts.is_empty() {
            Ok(format!("{drive}/"))
        } else {
            Ok(format!("{drive}/{}", parts.join("/")))
        }
    } else {
        if !raw.starts_with('/') {
            return Err(DomainError::invalid_input(
                "workspace_path_not_absolute",
                "请输入工作目录的绝对路径",
            ));
        }
        let mut parts: Vec<&str> = Vec::new();
        for seg in raw.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                other => parts.push(other),
            }
        }
        if parts.is_empty() {
            Ok("/".to_string())
        } else {
            Ok(format!("/{}", parts.join("/")))
        }
    }
}

/// Strip Windows verbatim path prefixes (`\\?\`, `\\?\UNC\`, `//?/`, `//?/UNC/`),
/// commonly emitted by `std::fs::canonicalize` on Windows.
pub fn strip_windows_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("\\\\?\\") {
        if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("unc\\") {
            return format!("\\\\{}", &rest[4..]);
        }
        return rest.to_string();
    }
    if let Some(rest) = raw.strip_prefix("//?/") {
        if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("unc/") {
            return format!("//{}", &rest[4..]);
        }
        return rest.to_string();
    }
    raw.to_string()
}

/// Normalize an absolute POSIX or Windows workspace path.
pub fn normalize_workspace_path(value: &str) -> Result<String, DomainError> {
    let stripped = strip_windows_verbatim_prefix(value.trim());
    let trimmed = stripped.trim();
    let is_windows = has_windows_drive(trimmed);
    normalize_slashes_and_dots(trimmed, is_windows)
}

/// Canonical identity for comparing workspace paths (case-folded on Windows drive paths).
pub fn normalize_workspace_identity(value: &str) -> String {
    let stripped = strip_windows_verbatim_prefix(value.trim());
    match normalize_workspace_path(&stripped) {
        Ok(path) => {
            if has_windows_drive(&path) {
                path.to_ascii_lowercase()
            } else {
                path
            }
        }
        Err(_) => {
            let replaced = stripped.trim().replace('\\', "/");
            if replaced.starts_with("//") {
                replaced.to_ascii_lowercase()
            } else {
                replaced
            }
        }
    }
}

/// Resolve a path on disk via canonicalize when possible (matching `Path(p).resolve()`),
/// falling back to lexical normalization for non-existent paths.
fn resolve_disk_identity(path: &str) -> String {
    let cleaned_input = strip_windows_verbatim_prefix(path.trim());
    let p = Path::new(&cleaned_input);
    if let Ok(canon) = fs::canonicalize(p) {
        let stripped = strip_windows_verbatim_prefix(&canon.to_string_lossy());
        return normalize_workspace_identity(&stripped);
    }
    // Resolve longest existing ancestor so symlinked prefixes like /var -> /private/var match.
    let mut missing_tail: Vec<String> = Vec::new();
    let mut cursor: PathBuf = p.to_path_buf();
    while !cursor.exists() {
        let Some(name) = cursor.file_name() else {
            break;
        };
        missing_tail.push(name.to_string_lossy().into_owned());
        if !cursor.pop() {
            break;
        }
    }
    if cursor.exists() {
        if let Ok(mut resolved) = fs::canonicalize(&cursor) {
            for seg in missing_tail.into_iter().rev() {
                resolved.push(seg);
            }
            let stripped = strip_windows_verbatim_prefix(&resolved.to_string_lossy());
            return normalize_workspace_identity(&stripped);
        }
    }
    // Lexical cleanup using Path components if needed.
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other),
        }
    }
    let stripped = strip_windows_verbatim_prefix(&clean.to_string_lossy());
    normalize_workspace_identity(&stripped)
}

pub fn workspace_in_use(workspace_path: &str, existing_paths: &[String]) -> bool {
    let identity = normalize_workspace_identity(workspace_path);
    existing_paths
        .iter()
        .any(|existing| normalize_workspace_identity(existing) == identity)
}

/// Compute `<parent>/<repo>-<slug>` sibling path for a worktree channel.
pub fn sibling_worktree_path(
    source_workspace_path: &str,
    slug: &str,
) -> Result<String, DomainError> {
    let normalized = normalize_workspace_path(source_workspace_path)?;
    let is_windows = has_windows_drive(&normalized);
    if normalized == "/" || (is_windows && normalized.len() <= 3) {
        return Err(DomainError::invalid_input(
            "worktree_parent_required",
            "仓库位于根目录，无法在同级目录创建 worktree",
        ));
    }
    let Some(slash_idx) = normalized.rfind('/') else {
        return Err(DomainError::invalid_input(
            "worktree_parent_required",
            "仓库位于根目录，无法在同级目录创建 worktree",
        ));
    };
    let repo_name = &normalized[slash_idx + 1..];
    if repo_name.is_empty() {
        return Err(DomainError::invalid_input(
            "worktree_parent_required",
            "仓库位于根目录，无法在同级目录创建 worktree",
        ));
    }
    let parent = if slash_idx == 0 {
        "/"
    } else if is_windows && slash_idx == 2 {
        &normalized[..3]
    } else {
        &normalized[..slash_idx]
    };
    let candidate = if parent.ends_with('/') {
        format!("{parent}{repo_name}-{slug}")
    } else {
        format!("{parent}/{repo_name}-{slug}")
    };
    normalize_workspace_path(&candidate)
}

pub fn worktree_branch_name(slug: &str) -> String {
    format!("conflua/{slug}")
}

/// Response payload for `GET /api/room/{room_id}/worktree-context`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomWorktreeContext {
    pub is_git_repo: bool,
    pub is_repository_root: bool,
    pub current_branch: Option<String>,
    pub head_commit: Option<String>,
    pub head_short_commit: Option<String>,
    pub branches: Vec<String>,
    pub error_code: Option<String>,
}

impl RoomWorktreeContext {
    fn error(is_git_repo: bool, is_repository_root: bool, code: &str) -> Self {
        Self {
            is_git_repo,
            is_repository_root,
            current_branch: None,
            head_commit: None,
            head_short_commit: None,
            branches: Vec::new(),
            error_code: Some(code.to_string()),
        }
    }
}

/// Resolved base branch and commit for worktree creation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWorktreeBase {
    pub base_branch: Option<String>,
    pub base_commit: String,
}

/// Result of creating and verifying a sibling git worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedWorktree {
    pub working_path: String,
    pub branch: String,
    pub base_branch: Option<String>,
    pub base_commit: String,
}

/// Internal git inspection state for `preview_removal` (includes `branch_tip` for safe deletion).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeRemovalState {
    pub directory_exists: bool,
    pub is_valid_worktree: bool,
    pub is_dirty: bool,
    pub uncommitted_changes_count: usize,
    pub current_branch: Option<String>,
    pub branch_matches_channel: bool,
    pub branch_exists: bool,
    pub branch_checked_out_elsewhere: bool,
    pub unmerged_commit_count: usize,
    pub is_branch_merged_or_unchanged: bool,
    pub can_remove_worktree: bool,
    pub worktree_block_reason: Option<String>,
    pub can_delete_branch: bool,
    pub requires_force_delete_branch: bool,
    pub branch_block_reason: Option<String>,
    pub branch_tip: Option<String>,
}

impl WorktreeRemovalState {
    fn blocked_both(directory_exists: bool, reason: &str) -> Self {
        Self {
            directory_exists,
            is_valid_worktree: false,
            is_dirty: false,
            uncommitted_changes_count: 0,
            current_branch: None,
            branch_matches_channel: false,
            branch_exists: false,
            branch_checked_out_elsewhere: false,
            unmerged_commit_count: 0,
            is_branch_merged_or_unchanged: false,
            can_remove_worktree: false,
            worktree_block_reason: Some(reason.to_string()),
            can_delete_branch: false,
            requires_force_delete_branch: false,
            branch_block_reason: Some(reason.to_string()),
            branch_tip: None,
        }
    }

    pub fn into_preview(
        self,
        channel_id: String,
        working_path: String,
        branch: Option<String>,
        base_branch: Option<String>,
        base_commit: Option<String>,
    ) -> WorktreeRemovalPreview {
        WorktreeRemovalPreview {
            channel_id,
            working_path,
            branch,
            base_branch,
            base_commit,
            directory_exists: self.directory_exists,
            is_valid_worktree: self.is_valid_worktree,
            is_dirty: self.is_dirty,
            uncommitted_changes_count: self.uncommitted_changes_count,
            current_branch: self.current_branch,
            branch_matches_channel: self.branch_matches_channel,
            branch_exists: self.branch_exists,
            branch_checked_out_elsewhere: self.branch_checked_out_elsewhere,
            unmerged_commit_count: self.unmerged_commit_count,
            is_branch_merged_or_unchanged: self.is_branch_merged_or_unchanged,
            can_remove_worktree: self.can_remove_worktree,
            worktree_block_reason: self.worktree_block_reason,
            can_delete_branch: self.can_delete_branch,
            requires_force_delete_branch: self.requires_force_delete_branch,
            branch_block_reason: self.branch_block_reason,
        }
    }
}

/// Response payload for `GET /api/channel/{channel_id}/worktree-removal-preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRemovalPreview {
    pub channel_id: String,
    pub working_path: String,
    pub branch: Option<String>,
    pub base_branch: Option<String>,
    pub base_commit: Option<String>,
    pub directory_exists: bool,
    pub is_valid_worktree: bool,
    pub is_dirty: bool,
    pub uncommitted_changes_count: usize,
    pub current_branch: Option<String>,
    pub branch_matches_channel: bool,
    pub branch_exists: bool,
    pub branch_checked_out_elsewhere: bool,
    pub unmerged_commit_count: usize,
    pub is_branch_merged_or_unchanged: bool,
    pub can_remove_worktree: bool,
    pub worktree_block_reason: Option<String>,
    pub can_delete_branch: bool,
    pub requires_force_delete_branch: bool,
    pub branch_block_reason: Option<String>,
}

enum RawGitError {
    Unavailable,
    Timeout,
}

struct RawGitOutput {
    returncode: i32,
    stdout: String,
}

/// Subprocess Git worktree driver matching `src/conflua/infrastructure/git/worktrees.py`.
#[derive(Debug, Clone)]
pub struct GitWorktreeDriver {
    timeout: Duration,
}

impl Default for GitWorktreeDriver {
    fn default() -> Self {
        Self::new(GIT_WORKTREE_TIMEOUT_SECONDS)
    }
}

impl GitWorktreeDriver {
    pub fn new(timeout_seconds: f64) -> Self {
        Self {
            timeout: Duration::from_secs_f64(timeout_seconds.max(0.2)),
        }
    }

    fn run_raw(&self, source: &str, args: &[&str]) -> Result<RawGitOutput, RawGitError> {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(source)
            .args(args)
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

        let mut child = cmd.spawn().map_err(|_| RawGitError::Unavailable)?;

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
                        return Err(RawGitError::Timeout);
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err(RawGitError::Unavailable);
                }
            }
        };

        let stdout_bytes = out_handle.join().unwrap_or_default();
        let _ = err_handle.join();
        Ok(RawGitOutput {
            returncode: status.code().unwrap_or(1),
            stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        })
    }

    fn run(&self, source: &str, args: &[&str]) -> Result<String, DomainError> {
        let out = self.run_raw(source, args).map_err(|err| match err {
            RawGitError::Timeout => DomainError::conflict(
                "worktree_operation_uncertain",
                "Git 操作超时，进程状态需要人工核对",
            ),
            RawGitError::Unavailable => {
                DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
            }
        })?;
        if out.returncode != 0 {
            return Err(DomainError::invalid_input(
                "worktree_git_failed",
                "Git 操作失败，请核对仓库状态",
            ));
        }
        Ok(out.stdout.trim().to_string())
    }

    fn require_repository_root(&self, source: &str) -> Result<(), DomainError> {
        let root = self.run(source, &["rev-parse", "--show-toplevel"])?;
        if resolve_disk_identity(&root) != resolve_disk_identity(source) {
            return Err(DomainError::invalid_input(
                "worktree_repository_root_required",
                "创建 worktree 需要仓库根目录",
            ));
        }
        Ok(())
    }

    /// Inspect Git repository metadata for a room workspace path.
    pub fn worktree_context(&self, source: &str) -> RoomWorktreeContext {
        let top_result = match self.run_raw(source, &["rev-parse", "--show-toplevel"]) {
            Ok(out) => out,
            Err(RawGitError::Unavailable) => {
                return RoomWorktreeContext::error(false, false, "worktree_git_unavailable");
            }
            Err(RawGitError::Timeout) => {
                return RoomWorktreeContext::error(false, false, "worktree_git_failed");
            }
        };
        if top_result.returncode != 0 {
            return RoomWorktreeContext::error(false, false, "worktree_git_failed");
        }
        let top_level = top_result.stdout.trim();
        if resolve_disk_identity(top_level) != resolve_disk_identity(source) {
            return RoomWorktreeContext::error(true, false, "worktree_repository_root_required");
        }

        let head_result = match self.run_raw(source, &["rev-parse", "--verify", "HEAD^{commit}"]) {
            Ok(out) => out,
            Err(RawGitError::Unavailable) => {
                return RoomWorktreeContext::error(true, true, "worktree_git_unavailable");
            }
            Err(RawGitError::Timeout) => {
                return RoomWorktreeContext::error(true, true, "worktree_git_failed");
            }
        };
        let head_commit = head_result.stdout.trim().to_string();
        if head_result.returncode != 0 || head_commit.is_empty() {
            return RoomWorktreeContext::error(true, true, "worktree_git_failed");
        }

        let short_result = match self.run_raw(source, &["rev-parse", "--short", "HEAD"]) {
            Ok(out) => out,
            Err(RawGitError::Unavailable) => {
                return RoomWorktreeContext::error(true, true, "worktree_git_unavailable");
            }
            Err(RawGitError::Timeout) => {
                return RoomWorktreeContext::error(true, true, "worktree_git_failed");
            }
        };
        let head_short_commit =
            if short_result.returncode == 0 && !short_result.stdout.trim().is_empty() {
                short_result.stdout.trim().to_string()
            } else {
                head_commit.chars().take(7).collect()
            };

        let branch_result =
            match self.run_raw(source, &["symbolic-ref", "--quiet", "--short", "HEAD"]) {
                Ok(out) => out,
                Err(RawGitError::Unavailable) => {
                    return RoomWorktreeContext::error(true, true, "worktree_git_unavailable");
                }
                Err(RawGitError::Timeout) => {
                    return RoomWorktreeContext::error(true, true, "worktree_git_failed");
                }
            };
        let current_branch =
            if branch_result.returncode == 0 && !branch_result.stdout.trim().is_empty() {
                Some(branch_result.stdout.trim().to_string())
            } else {
                None
            };

        let refs_result = match self.run_raw(
            source,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "--sort=refname",
                "refs/heads",
                "refs/remotes",
            ],
        ) {
            Ok(out) => out,
            Err(RawGitError::Unavailable) => {
                return RoomWorktreeContext::error(true, true, "worktree_git_unavailable");
            }
            Err(RawGitError::Timeout) => {
                return RoomWorktreeContext::error(true, true, "worktree_git_failed");
            }
        };
        if refs_result.returncode != 0 {
            return RoomWorktreeContext::error(true, true, "worktree_git_failed");
        }

        let mut local_branches: Vec<String> = Vec::new();
        let mut remote_branches: Vec<String> = Vec::new();
        for raw_ref in refs_result.stdout.lines() {
            let reference = raw_ref.trim();
            if reference.is_empty() {
                continue;
            }
            if let Some(name) = reference.strip_prefix("refs/heads/") {
                local_branches.push(name.to_string());
            } else if let Some(name) = reference.strip_prefix("refs/remotes/") {
                if !reference.ends_with("/HEAD") {
                    remote_branches.push(name.to_string());
                }
            }
        }
        local_branches.sort();
        remote_branches.sort();

        let mut ordered: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        if let Some(ref cur) = current_branch {
            ordered.push(cur.clone());
            seen.insert(cur.clone());
        }
        for name in local_branches.into_iter().chain(remote_branches) {
            if seen.insert(name.clone()) {
                ordered.push(name);
            }
        }

        RoomWorktreeContext {
            is_git_repo: true,
            is_repository_root: true,
            current_branch,
            head_commit: Some(head_commit),
            head_short_commit: Some(head_short_commit),
            branches: ordered,
            error_code: None,
        }
    }

    /// Resolve a base branch/ref strictly (no silent fallback to HEAD when `base_branch` is missing).
    pub fn resolve_base(
        &self,
        source: &str,
        base_branch: Option<&str>,
    ) -> Result<ResolvedWorktreeBase, DomainError> {
        self.require_repository_root(source)?;
        if let Some(bb) = base_branch {
            let rev_arg = format!("{bb}^{{commit}}");
            let out = self
                .run_raw(
                    source,
                    &["rev-parse", "--verify", "--end-of-options", &rev_arg],
                )
                .map_err(|err| match err {
                    RawGitError::Timeout => DomainError::conflict(
                        "worktree_operation_uncertain",
                        "Git 操作超时，进程状态需要人工核对",
                    ),
                    RawGitError::Unavailable => {
                        DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                    }
                })?;
            let commit = out.stdout.trim();
            if out.returncode != 0 || commit.is_empty() {
                return Err(DomainError::invalid_input(
                    "worktree_base_branch_not_found",
                    format!("基准分支或引用不存在：{bb}"),
                ));
            }
            return Ok(ResolvedWorktreeBase {
                base_branch: Some(bb.to_string()),
                base_commit: commit.to_string(),
            });
        }

        let commit = self.run(source, &["rev-parse", "--verify", "HEAD^{commit}"])?;
        let branch_result = self
            .run_raw(source, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .map_err(|err| match err {
                RawGitError::Timeout => DomainError::conflict(
                    "worktree_operation_uncertain",
                    "Git 操作超时，进程状态需要人工核对",
                ),
                RawGitError::Unavailable => {
                    DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                }
            })?;
        let current_branch =
            if branch_result.returncode == 0 && !branch_result.stdout.trim().is_empty() {
                Some(branch_result.stdout.trim().to_string())
            } else {
                None
            };
        Ok(ResolvedWorktreeBase {
            base_branch: current_branch,
            base_commit: commit,
        })
    }

    pub fn available(&self, source: &str, path: &str, branch: &str) -> Result<(), DomainError> {
        let p = Path::new(path);
        if p.exists() || fs::symlink_metadata(p).is_ok() {
            return Err(DomainError::conflict(
                "worktree_path_exists",
                "Worktree 目录已存在",
            ));
        }
        let ref_name = format!("refs/heads/{branch}");
        let branches = self.run(
            source,
            &["for-each-ref", "--format=%(refname)", "--", &ref_name],
        )?;
        if !branches.is_empty() {
            return Err(DomainError::conflict(
                "worktree_branch_exists",
                "Worktree 分支已存在",
            ));
        }
        Ok(())
    }

    pub fn create(
        &self,
        source: &str,
        path: &str,
        branch: &str,
        commit: &str,
    ) -> Result<(), DomainError> {
        if let Some(parent) = Path::new(path).parent() {
            fs::create_dir_all(parent).map_err(|_| {
                DomainError::invalid_input("worktree_git_unavailable", "无法创建 Worktree 上级目录")
            })?;
        }
        self.run(
            source,
            &["worktree", "add", "-b", branch, "--", path, commit],
        )?;
        Ok(())
    }

    pub fn verify(
        &self,
        source: &str,
        path: &str,
        branch: &str,
        commit: &str,
    ) -> Result<(), DomainError> {
        let common = self.run(
            source,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let target_common = self.run(
            path,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let root = self.run(path, &["rev-parse", "--show-toplevel"])?;
        let head = self.run(path, &["rev-parse", "HEAD"])?;
        let sym = self.run(path, &["symbolic-ref", "HEAD"])?;
        let expected_ref = format!("refs/heads/{branch}");

        if resolve_disk_identity(&common) != resolve_disk_identity(&target_common)
            || resolve_disk_identity(&root) != resolve_disk_identity(path)
            || head != commit
            || sym != expected_ref
        {
            return Err(DomainError::conflict(
                "worktree_identity_mismatch",
                "Worktree 身份不匹配",
            ));
        }
        Ok(())
    }

    /// Full worktree creation orchestration matching `ChannelService.create`:
    /// - validates explicit `worktree_name` & `base_branch`
    /// - computes sibling `<parent>/<repo>-<slug>` and `conflua/<slug>` with collision avoidance
    /// - resolves base branch strictly (no silent fallback)
    /// - runs `available` -> `create` -> `verify`
    pub fn create_worktree(
        &self,
        source: &str,
        channel_name: &str,
        worktree_name: Option<&str>,
        base_branch: Option<&str>,
        existing_paths: &[String],
    ) -> Result<CreatedWorktree, DomainError> {
        let raw_wt = worktree_name.map(str::trim).filter(|s| !s.is_empty());
        let raw_base = base_branch.map(str::trim).filter(|s| !s.is_empty());

        let explicit_slug = match raw_wt {
            Some(v) => Some(normalize_worktree_name(v)?),
            None => None,
        };
        let explicit_base = match raw_base {
            Some(v) => Some(normalize_worktree_base_branch(v)?),
            None => None,
        };

        let mut candidate_targets: Vec<(String, String)> = Vec::new();
        if let Some(ref slug) = explicit_slug {
            let explicit_path = sibling_worktree_path(source, slug)?;
            if workspace_in_use(&explicit_path, existing_paths) {
                return Err(DomainError::conflict(
                    "worktree_path_exists",
                    "该目录已被使用",
                ));
            }
            candidate_targets.push((explicit_path, worktree_branch_name(slug)));
        } else {
            let base_slug = derive_worktree_slug(channel_name);
            for slug in candidate_worktree_slugs(&base_slug, 99) {
                let candidate_path = sibling_worktree_path(source, &slug)?;
                if !workspace_in_use(&candidate_path, existing_paths) {
                    candidate_targets.push((candidate_path, worktree_branch_name(&slug)));
                }
            }
            if candidate_targets.is_empty() {
                return Err(DomainError::conflict(
                    "worktree_path_exists",
                    "该目录已被使用",
                ));
            }
        }

        let resolved_base = self.resolve_base(source, explicit_base.as_deref())?;
        let commit = resolved_base.base_commit;

        let mut selected: Option<(String, String)> = None;
        let mut last_conflict: Option<DomainError> = None;
        for (candidate_path, candidate_branch) in candidate_targets {
            if let Err(err) = self.available(source, &candidate_path, &candidate_branch) {
                if explicit_slug.is_some()
                    || !matches!(
                        err.code.as_str(),
                        "worktree_path_exists" | "worktree_branch_exists"
                    )
                {
                    return Err(err);
                }
                last_conflict = Some(err);
                continue;
            }
            match self.create(source, &candidate_path, &candidate_branch, &commit) {
                Ok(()) => {
                    selected = Some((candidate_path, candidate_branch));
                    break;
                }
                Err(err) if err.code == "worktree_operation_uncertain" => {
                    return Err(DomainError::conflict(
                        "worktree_operation_uncertain",
                        format!(
                            "Git 操作超时，目标目录 {candidate_path} 或分支 {candidate_branch} 状态不确定，请先核对 Git 与频道状态"
                        ),
                    ));
                }
                Err(err) if explicit_slug.is_none() && err.code == "worktree_git_failed" => {
                    if let Err(conflict) =
                        self.available(source, &candidate_path, &candidate_branch)
                    {
                        if matches!(
                            conflict.code.as_str(),
                            "worktree_path_exists" | "worktree_branch_exists"
                        ) {
                            last_conflict = Some(conflict);
                            continue;
                        }
                        return Err(conflict);
                    }
                    return Err(err);
                }
                Err(err) => return Err(err),
            }
        }

        let (selected_path, selected_branch) = match selected {
            Some(pair) => pair,
            None => {
                return Err(last_conflict.unwrap_or_else(|| {
                    DomainError::conflict("worktree_path_exists", "该目录已被使用")
                }));
            }
        };

        if let Err(err) = self.verify(source, &selected_path, &selected_branch, &commit) {
            if matches!(
                err.code.as_str(),
                "worktree_operation_uncertain" | "worktree_identity_mismatch"
            ) {
                return Err(DomainError::conflict(
                    err.code,
                    format!(
                        "Worktree 校验未确认（目录 {selected_path}，分支 {selected_branch}），请先核对 Git 与频道状态"
                    ),
                ));
            }
            return Err(err);
        }

        Ok(CreatedWorktree {
            working_path: selected_path,
            branch: selected_branch,
            base_branch: resolved_base.base_branch,
            base_commit: commit,
        })
    }

    fn resolve_commit_optional(
        &self,
        source: &str,
        reference: &str,
    ) -> Result<Option<String>, RawGitError> {
        let rev_arg = format!("{reference}^{{commit}}");
        let out = self.run_raw(
            source,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &rev_arg,
            ],
        )?;
        let trimmed = out.stdout.trim();
        if out.returncode == 0 && !trimmed.is_empty() {
            Ok(Some(trimmed.to_string()))
        } else {
            Ok(None)
        }
    }

    fn is_ancestor(
        &self,
        source: &str,
        ancestor: &str,
        descendant: &str,
    ) -> Result<bool, RawGitError> {
        let out = self.run_raw(
            source,
            &["merge-base", "--is-ancestor", ancestor, descendant],
        )?;
        Ok(out.returncode == 0)
    }

    fn branch_checked_out_elsewhere(
        &self,
        source: &str,
        branch: &str,
        target_identity: &str,
    ) -> Result<Option<bool>, RawGitError> {
        let out = self.run_raw(source, &["worktree", "list", "--porcelain"])?;
        if out.returncode != 0 {
            return Ok(None);
        }
        let target_ref = format!("refs/heads/{branch}");
        let mut current_worktree: Option<&str> = None;
        for raw_line in out.stdout.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                current_worktree = None;
                continue;
            }
            if let Some(wt) = line.strip_prefix("worktree ") {
                current_worktree = Some(wt.trim());
            } else if let Some(br) = line.strip_prefix("branch ") {
                if let Some(wt) = current_worktree {
                    if br.trim() == target_ref && resolve_disk_identity(wt) != target_identity {
                        return Ok(Some(true));
                    }
                }
            }
        }
        Ok(Some(false))
    }

    /// Inspect worktree directory and branch safety before removal.
    pub fn preview_removal(
        &self,
        source: &str,
        path: &str,
        branch: Option<&str>,
        base_branch: Option<&str>,
        base_commit: Option<&str>,
    ) -> WorktreeRemovalState {
        let target_path = Path::new(path);
        let directory_exists = target_path.exists() || fs::symlink_metadata(target_path).is_ok();

        let source_common_result = match self.run_raw(
            source,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        ) {
            Ok(out) => out,
            Err(RawGitError::Unavailable) => {
                return WorktreeRemovalState::blocked_both(
                    directory_exists,
                    "worktree_git_unavailable",
                );
            }
            Err(RawGitError::Timeout) => {
                return WorktreeRemovalState::blocked_both(directory_exists, "worktree_git_failed");
            }
        };
        if source_common_result.returncode != 0 || source_common_result.stdout.trim().is_empty() {
            return WorktreeRemovalState::blocked_both(directory_exists, "worktree_git_failed");
        }

        let source_common_identity = resolve_disk_identity(source_common_result.stdout.trim());
        let source_identity = resolve_disk_identity(source);
        let target_identity = resolve_disk_identity(path);
        let same_as_source = target_identity == source_identity;

        let mut is_valid_worktree = false;
        let mut is_dirty = false;
        let mut uncommitted_changes_count: usize = 0;
        let mut current_branch: Option<String> = None;
        let branch_matches_channel: bool;
        let mut can_remove_worktree = false;
        let mut worktree_block_reason: Option<String> = None;

        if same_as_source {
            worktree_block_reason = Some("worktree_identity_mismatch".to_string());
            branch_matches_channel = false;
        } else if !directory_exists {
            can_remove_worktree = true;
            branch_matches_channel = true;
        } else if !target_path.is_dir() {
            worktree_block_reason = Some("worktree_identity_mismatch".to_string());
            branch_matches_channel = false;
        } else {
            let inspect_res =
                (|| -> Result<(RawGitOutput, RawGitOutput, RawGitOutput), RawGitError> {
                    let toplevel = self.run_raw(path, &["rev-parse", "--show-toplevel"])?;
                    let target_common = self.run_raw(
                        path,
                        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
                    )?;
                    let target_git_dir =
                        self.run_raw(path, &["rev-parse", "--path-format=absolute", "--git-dir"])?;
                    Ok((toplevel, target_common, target_git_dir))
                })();
            match inspect_res {
                Err(RawGitError::Unavailable) => {
                    worktree_block_reason = Some("worktree_git_unavailable".to_string());
                    branch_matches_channel = false;
                }
                Err(RawGitError::Timeout) => {
                    worktree_block_reason = Some("worktree_git_failed".to_string());
                    branch_matches_channel = false;
                }
                Ok((toplevel, target_common, target_git_dir)) => {
                    if toplevel.returncode != 0
                        || target_common.returncode != 0
                        || target_git_dir.returncode != 0
                        || toplevel.stdout.trim().is_empty()
                        || target_common.stdout.trim().is_empty()
                        || target_git_dir.stdout.trim().is_empty()
                    {
                        worktree_block_reason = Some("worktree_identity_mismatch".to_string());
                        branch_matches_channel = false;
                    } else {
                        let toplevel_identity = resolve_disk_identity(toplevel.stdout.trim());
                        let target_common_identity =
                            resolve_disk_identity(target_common.stdout.trim());
                        let target_git_dir_identity =
                            resolve_disk_identity(target_git_dir.stdout.trim());
                        let is_linked = target_git_dir_identity != source_common_identity;
                        if toplevel_identity != target_identity
                            || target_common_identity != source_common_identity
                            || !is_linked
                        {
                            worktree_block_reason = Some("worktree_identity_mismatch".to_string());
                            branch_matches_channel = false;
                        } else {
                            is_valid_worktree = true;
                            let status_pair =
                                (|| -> Result<(RawGitOutput, RawGitOutput), RawGitError> {
                                    let st = self.run_raw(
                                        path,
                                        &["status", "--porcelain=v1", "--untracked-files=normal"],
                                    )?;
                                    let hb = self.run_raw(
                                        path,
                                        &["symbolic-ref", "--quiet", "--short", "HEAD"],
                                    )?;
                                    Ok((st, hb))
                                })();
                            match status_pair {
                                Err(RawGitError::Unavailable) => {
                                    worktree_block_reason =
                                        Some("worktree_git_unavailable".to_string());
                                    branch_matches_channel = false;
                                }
                                Err(RawGitError::Timeout) => {
                                    worktree_block_reason = Some("worktree_git_failed".to_string());
                                    branch_matches_channel = false;
                                }
                                Ok((status_result, head_branch_result)) => {
                                    if status_result.returncode != 0 {
                                        worktree_block_reason =
                                            Some("worktree_git_failed".to_string());
                                    } else {
                                        let dirty_count = status_result
                                            .stdout
                                            .lines()
                                            .filter(|l| !l.is_empty())
                                            .count();
                                        uncommitted_changes_count = dirty_count;
                                        is_dirty = dirty_count > 0;
                                        if is_dirty {
                                            worktree_block_reason =
                                                Some("worktree_dirty".to_string());
                                        } else {
                                            can_remove_worktree = true;
                                        }
                                    }
                                    current_branch = if head_branch_result.returncode == 0
                                        && !head_branch_result.stdout.trim().is_empty()
                                    {
                                        Some(head_branch_result.stdout.trim().to_string())
                                    } else {
                                        None
                                    };
                                    branch_matches_channel =
                                        branch.is_some() && current_branch.as_deref() == branch;
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut branch_exists = false;
        let mut branch_tip: Option<String> = None;
        let mut branch_checked_out_elsewhere = false;
        let mut unmerged_commit_count: usize = 0;
        let mut is_branch_merged_or_unchanged = true;
        let mut can_delete_branch = false;
        let mut requires_force_delete_branch = false;
        let mut branch_block_reason: Option<String> = None;

        let branch_opt = branch.map(str::trim).filter(|s| !s.is_empty());
        let Some(br_name) = branch_opt else {
            branch_block_reason = Some("worktree_branch_missing".to_string());
            return WorktreeRemovalState {
                directory_exists,
                is_valid_worktree,
                is_dirty,
                uncommitted_changes_count,
                current_branch,
                branch_matches_channel,
                branch_exists,
                branch_checked_out_elsewhere,
                unmerged_commit_count,
                is_branch_merged_or_unchanged,
                can_remove_worktree,
                worktree_block_reason,
                can_delete_branch,
                requires_force_delete_branch,
                branch_block_reason,
                branch_tip,
            };
        };

        let ref_arg = format!("refs/heads/{br_name}");
        match self.run_raw(
            source,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &ref_arg,
            ],
        ) {
            Err(RawGitError::Unavailable) => {
                branch_block_reason = Some("worktree_git_unavailable".to_string());
                is_branch_merged_or_unchanged = false;
            }
            Err(RawGitError::Timeout) => {
                branch_block_reason = Some("worktree_git_failed".to_string());
                is_branch_merged_or_unchanged = false;
            }
            Ok(tip_result) => {
                let tip = tip_result.stdout.trim();
                if tip_result.returncode != 0 || tip.is_empty() {
                    branch_exists = false;
                    branch_block_reason = Some("worktree_branch_missing".to_string());
                } else {
                    branch_exists = true;
                    branch_tip = Some(tip.to_string());
                    let branch_check = (|| -> Result<(), RawGitError> {
                        let in_use =
                            self.branch_checked_out_elsewhere(source, br_name, &target_identity)?;
                        let Some(in_use) = in_use else {
                            branch_block_reason = Some("worktree_git_failed".to_string());
                            is_branch_merged_or_unchanged = false;
                            return Ok(());
                        };
                        branch_checked_out_elsewhere = in_use;

                        let mut reference_commits: Vec<String> = Vec::new();
                        let head_commit = self.resolve_commit_optional(source, "HEAD")?;
                        if let Some(ref c) = head_commit {
                            reference_commits.push(c.clone());
                        }
                        let base_branch_commit = match base_branch.filter(|s| !s.is_empty()) {
                            Some(bb) => self.resolve_commit_optional(source, bb)?,
                            None => None,
                        };
                        if let Some(ref c) = base_branch_commit {
                            reference_commits.push(c.clone());
                        }
                        let resolved_base_commit = match base_commit.filter(|s| !s.is_empty()) {
                            Some(bc) => self.resolve_commit_optional(source, bc)?,
                            None => None,
                        };
                        if let Some(ref c) = resolved_base_commit {
                            reference_commits.push(c.clone());
                        }

                        let unchanged = base_commit.is_some_and(|bc| bc == tip)
                            || resolved_base_commit.as_deref() == Some(tip);
                        let merged_into_head = match head_commit.as_deref() {
                            Some(hc) => self.is_ancestor(source, tip, hc)?,
                            None => false,
                        };
                        let merged_into_base = match base_branch_commit.as_deref() {
                            Some(bbc) => self.is_ancestor(source, tip, bbc)?,
                            None => false,
                        };

                        if unchanged || merged_into_head || merged_into_base {
                            is_branch_merged_or_unchanged = true;
                            unmerged_commit_count = 0;
                        } else {
                            is_branch_merged_or_unchanged = false;
                            let mut unique_refs: Vec<String> = Vec::new();
                            let mut seen_refs: HashSet<String> = HashSet::new();
                            for r in reference_commits {
                                if seen_refs.insert(r.clone()) {
                                    unique_refs.push(r);
                                }
                            }
                            let mut args: Vec<&str> = vec!["rev-list", "--count", tip];
                            if !unique_refs.is_empty() {
                                args.push("--not");
                                for r in &unique_refs {
                                    args.push(r.as_str());
                                }
                            }
                            let count_result = self.run_raw(source, &args)?;
                            let parsed = if count_result.returncode == 0 {
                                count_result.stdout.trim().parse::<usize>().ok()
                            } else {
                                None
                            };
                            unmerged_commit_count = parsed.map(|n| n.max(1)).unwrap_or(1);
                        }

                        if branch_checked_out_elsewhere {
                            branch_block_reason = Some("worktree_branch_in_use".to_string());
                            can_delete_branch = false;
                            requires_force_delete_branch = false;
                        } else if directory_exists && is_valid_worktree && !branch_matches_channel {
                            branch_block_reason = Some("worktree_branch_switched".to_string());
                            can_delete_branch = false;
                            requires_force_delete_branch = false;
                        } else {
                            branch_block_reason = None;
                            can_delete_branch = true;
                            requires_force_delete_branch = !is_branch_merged_or_unchanged;
                        }
                        Ok(())
                    })();
                    match branch_check {
                        Ok(()) => {}
                        Err(RawGitError::Unavailable) => {
                            branch_block_reason = Some("worktree_git_unavailable".to_string());
                            is_branch_merged_or_unchanged = false;
                        }
                        Err(RawGitError::Timeout) => {
                            branch_block_reason = Some("worktree_git_failed".to_string());
                            is_branch_merged_or_unchanged = false;
                        }
                    }
                }
            }
        }

        WorktreeRemovalState {
            directory_exists,
            is_valid_worktree,
            is_dirty,
            uncommitted_changes_count,
            current_branch,
            branch_matches_channel,
            branch_exists,
            branch_checked_out_elsewhere,
            unmerged_commit_count,
            is_branch_merged_or_unchanged,
            can_remove_worktree,
            worktree_block_reason,
            can_delete_branch,
            requires_force_delete_branch,
            branch_block_reason,
            branch_tip,
        }
    }

    /// Remove a clean worktree directory (never `--force`) or prune metadata if already absent.
    pub fn remove_worktree(&self, source: &str, path: &str) -> Result<(), DomainError> {
        let target_path = Path::new(path);
        if target_path.exists() || fs::symlink_metadata(target_path).is_ok() {
            if resolve_disk_identity(path) == resolve_disk_identity(source) {
                return Err(DomainError::conflict(
                    "worktree_identity_mismatch",
                    "Worktree 身份不匹配，已拦截删除",
                ));
            }
            let result = self
                .run_raw(source, &["worktree", "remove", "--", path])
                .map_err(|err| match err {
                    RawGitError::Timeout => DomainError::conflict(
                        "worktree_operation_uncertain",
                        "Git 移除 Worktree 超时，进程与目录状态需要人工核对",
                    ),
                    RawGitError::Unavailable => {
                        DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                    }
                })?;
            if result.returncode != 0 {
                return Err(DomainError::conflict(
                    "worktree_remove_failed",
                    "移除 Worktree 目录失败，请确认目录无未提交改动且未被进程占用",
                ));
            }
            return Ok(());
        }

        let prune_result =
            self.run_raw(source, &["worktree", "prune"])
                .map_err(|err| match err {
                    RawGitError::Timeout => DomainError::conflict(
                        "worktree_operation_uncertain",
                        "Git 清理 Worktree 元数据超时，状态需要人工核对",
                    ),
                    RawGitError::Unavailable => {
                        DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                    }
                })?;
        if prune_result.returncode != 0 {
            return Err(DomainError::conflict(
                "worktree_remove_failed",
                "清理已缺失 Worktree 的 Git 元数据失败",
            ));
        }
        Ok(())
    }

    /// Delete a worktree branch (`-d` unless `force == true` or verified safe tip matches).
    pub fn delete_branch(
        &self,
        source: &str,
        branch: &str,
        force: bool,
        safe_verified_tip: Option<&str>,
    ) -> Result<(), DomainError> {
        let ref_arg = format!("refs/heads/{branch}");
        let tip_result = self
            .run_raw(
                source,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    &ref_arg,
                ],
            )
            .map_err(|err| match err {
                RawGitError::Timeout => DomainError::conflict(
                    "worktree_operation_uncertain",
                    "Git 操作超时，进程状态需要人工核对",
                ),
                RawGitError::Unavailable => {
                    DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                }
            })?;
        if tip_result.returncode != 0 || tip_result.stdout.trim().is_empty() {
            return Ok(());
        }

        if force {
            let delete_result = self
                .run_raw(source, &["branch", "-D", "--", branch])
                .map_err(|err| match err {
                    RawGitError::Timeout => DomainError::conflict(
                        "worktree_operation_uncertain",
                        "Git 删除分支超时，分支状态需要人工核对",
                    ),
                    RawGitError::Unavailable => {
                        DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                    }
                })?;
            if delete_result.returncode != 0 {
                return Err(DomainError::conflict(
                    "worktree_branch_delete_failed",
                    "删除 Worktree 关联分支失败",
                ));
            }
            return Ok(());
        }

        let safe_result = self
            .run_raw(source, &["branch", "-d", "--", branch])
            .map_err(|err| match err {
                RawGitError::Timeout => DomainError::conflict(
                    "worktree_operation_uncertain",
                    "Git 删除分支超时，分支状态需要人工核对",
                ),
                RawGitError::Unavailable => {
                    DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                }
            })?;
        if safe_result.returncode == 0 {
            return Ok(());
        }

        if let Some(expected_tip) = safe_verified_tip {
            let recheck_result = self
                .run_raw(
                    source,
                    &[
                        "rev-parse",
                        "--verify",
                        "--quiet",
                        "--end-of-options",
                        &ref_arg,
                    ],
                )
                .map_err(|err| match err {
                    RawGitError::Timeout => DomainError::conflict(
                        "worktree_operation_uncertain",
                        "Git 操作超时，进程状态需要人工核对",
                    ),
                    RawGitError::Unavailable => {
                        DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                    }
                })?;
            if recheck_result.returncode != 0 || recheck_result.stdout.trim().is_empty() {
                return Ok(());
            }
            if recheck_result.stdout.trim() == expected_tip {
                let verified_delete = self
                    .run_raw(source, &["branch", "-D", "--", branch])
                    .map_err(|err| match err {
                        RawGitError::Timeout => DomainError::conflict(
                            "worktree_operation_uncertain",
                            "Git 删除分支超时，分支状态需要人工核对",
                        ),
                        RawGitError::Unavailable => DomainError::invalid_input(
                            "worktree_git_unavailable",
                            "无法完成 Git 操作",
                        ),
                    })?;
                if verified_delete.returncode == 0 {
                    return Ok(());
                }
            }
        }

        Err(DomainError::conflict(
            "worktree_branch_delete_failed",
            "删除 Worktree 关联分支失败",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_verbatim_prefix_is_stripped_and_identities_match() {
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\C:\Users\Dev\Repo"),
            r"C:\Users\Dev\Repo"
        );
        assert_eq!(
            strip_windows_verbatim_prefix("//?/D:/Projects/conflua"),
            "D:/Projects/conflua"
        );
        assert_eq!(
            strip_windows_verbatim_prefix(r"\\?\UNC\server\share\repo"),
            r"\\server\share\repo"
        );
        assert_eq!(
            strip_windows_verbatim_prefix("//?/unc/server/share/repo"),
            "//server/share/repo"
        );
        assert_eq!(
            normalize_workspace_path(r"\\?\C:\Users\Dev\Repo\").unwrap(),
            "C:/Users/Dev/Repo"
        );
        assert_eq!(
            normalize_workspace_identity(r"\\?\C:\Users\Dev\Repo"),
            normalize_workspace_identity("c:/users/dev/repo/")
        );
        assert_eq!(
            resolve_disk_identity(r"\\?\C:\NonExistent\Sub\..\Repo"),
            "c:/nonexistent/repo"
        );
    }
}
