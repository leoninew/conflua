use serde::{Deserialize, Serialize};

use crate::models::{
    WorkspaceEntryKind, WorkspaceGitFileStatus, WorkspaceLineEnding, WorkspaceRootKind,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRootItem {
    pub root_id: String,
    pub kind: WorkspaceRootKind,
    pub label: String,
    pub branch: Option<String>,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub path: String,
    pub is_git_repo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRootsResponse {
    pub room_id: String,
    pub roots: Vec<WorkspaceRootItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTreeEntry {
    pub name: String,
    pub path: String,
    pub kind: WorkspaceEntryKind,
    pub size: u64,
    pub mtime_ms: i64,
    pub hidden: bool,
    pub ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTreeResponse {
    pub root_id: String,
    pub root_path: String,
    pub current_path: String,
    pub entries: Vec<WorkspaceTreeEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSearchMatch {
    pub root_id: String,
    pub root_label: String,
    pub path: String,
    pub name: String,
    pub directory: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSearchResponse {
    pub query: String,
    pub matches: Vec<WorkspaceSearchMatch>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFileResponse {
    pub root_id: String,
    pub path: String,
    pub content: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub is_binary: bool,
    pub truncated: bool,
    pub encoding: String,
    pub line_ending: WorkspaceLineEnding,
    pub language_hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceGitInProgressOp {
    Merge,
    CherryPick,
    Rebase,
    Revert,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceBusyAgent {
    pub member_id: String,
    pub name: String,
    pub channel_id: String,
    pub channel_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceGitPullMode {
    #[default]
    FfOnly,
    Merge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitFileChange {
    pub path: String,
    pub old_path: Option<String>,
    pub status: WorkspaceGitFileStatus,
    pub insertions: Option<i64>,
    pub deletions: Option<i64>,
    pub index_status: String,
    pub worktree_status: String,
    pub staged: bool,
    pub unstaged: bool,
    pub conflicted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitRootChanges {
    pub root_id: String,
    pub root_label: String,
    pub kind: WorkspaceRootKind,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub is_git_repo: bool,
    pub branch: Option<String>,
    pub head_sha: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub in_progress_op: Option<WorkspaceGitInProgressOp>,
    pub staged_count: usize,
    pub unstaged_count: usize,
    pub conflicted_count: usize,
    #[serde(default)]
    pub busy_agents: Vec<WorkspaceBusyAgent>,
    pub files: Vec<WorkspaceGitFileChange>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitChangesResponse {
    pub room_id: String,
    pub total_count: usize,
    pub roots: Vec<WorkspaceGitRootChanges>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitDiffResponse {
    pub root_id: String,
    pub path: String,
    pub old_path: Option<String>,
    pub status: WorkspaceGitFileStatus,
    pub language_hint: String,
    pub original_exists: bool,
    pub modified_exists: bool,
    pub original_content: String,
    pub modified_content: String,
    pub is_binary: bool,
    pub truncated: bool,
    pub unified_diff: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceGitRefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCheckedOutWorktree {
    pub root_id: Option<String>,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub label: String,
    pub is_main: bool,
    pub is_current_root: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitRefItem {
    pub name: String,
    pub full_name: String,
    pub kind: WorkspaceGitRefKind,
    pub commit_sha: String,
    pub is_head: bool,
    pub upstream: Option<String>,
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_out_worktree: Option<WorkspaceGitCheckedOutWorktree>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitRefsResponse {
    pub root_id: String,
    pub head_branch: Option<String>,
    pub head_sha: Option<String>,
    pub is_detached: bool,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub in_progress_op: Option<WorkspaceGitInProgressOp>,
    #[serde(default)]
    pub busy_agents: Vec<WorkspaceBusyAgent>,
    pub refs: Vec<WorkspaceGitRefItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCommitRef {
    pub name: String,
    pub full_name: String,
    pub kind: WorkspaceGitRefKind,
    pub is_head: bool,
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_out_worktree: Option<WorkspaceGitCheckedOutWorktree>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCommitSummary {
    pub sha: String,
    pub short_sha: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author_name: String,
    pub author_email: String,
    pub authored_at: String,
    pub committer_name: String,
    pub committer_email: String,
    pub committed_at: String,
    pub refs: Vec<WorkspaceGitCommitRef>,
    pub is_head: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceGitLogOrder {
    #[default]
    Topo,
    Date,
    AuthorDate,
}

impl WorkspaceGitLogOrder {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "topo" => Some(Self::Topo),
            "date" => Some(Self::Date),
            "author-date" => Some(Self::AuthorDate),
            _ => None,
        }
    }

    pub fn git_flag(self) -> &'static str {
        match self {
            Self::Topo => "--topo-order",
            Self::Date => "--date-order",
            Self::AuthorDate => "--author-date-order",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceGitLogOptions<'a> {
    pub branches: &'a [String],
    pub include_remotes: bool,
    pub query: Option<&'a str>,
    pub author: Option<&'a str>,
    pub path: Option<&'a str>,
    pub order: WorkspaceGitLogOrder,
    pub first_parent: bool,
    pub limit: usize,
    pub skip: usize,
}

impl Default for WorkspaceGitLogOptions<'_> {
    fn default() -> Self {
        Self {
            branches: &[],
            include_remotes: true,
            query: None,
            author: None,
            path: None,
            order: WorkspaceGitLogOrder::Topo,
            first_parent: false,
            limit: crate::path_policy::DEFAULT_GIT_LOG_LIMIT,
            skip: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitLogResponse {
    pub root_id: String,
    pub head_sha: Option<String>,
    pub head_branch: Option<String>,
    pub is_detached: bool,
    pub commits: Vec<WorkspaceGitCommitSummary>,
    pub has_more: bool,
    pub next_skip: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCommitFileChange {
    pub path: String,
    pub old_path: Option<String>,
    pub status: WorkspaceGitFileStatus,
    pub insertions: Option<i64>,
    pub deletions: Option<i64>,
    pub is_binary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCommitStats {
    pub insertions: i64,
    pub deletions: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCommitDetailResponse {
    pub root_id: String,
    pub sha: String,
    pub short_sha: String,
    pub parents: Vec<String>,
    pub parent_index: usize,
    pub parent_sha: Option<String>,
    pub subject: String,
    pub body: String,
    pub author_name: String,
    pub author_email: String,
    pub authored_at: String,
    pub committer_name: String,
    pub committer_email: String,
    pub committed_at: String,
    pub refs: Vec<WorkspaceGitCommitRef>,
    pub is_head: bool,
    pub files: Vec<WorkspaceGitCommitFileChange>,
    pub total_files: usize,
    pub truncated: bool,
    pub stats: WorkspaceGitCommitStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCommitDiffResponse {
    pub root_id: String,
    pub sha: String,
    pub parent_index: usize,
    pub parent_sha: Option<String>,
    pub path: String,
    pub old_path: Option<String>,
    pub status: WorkspaceGitFileStatus,
    pub language_hint: String,
    pub original_exists: bool,
    pub modified_exists: bool,
    pub original_content: String,
    pub modified_content: String,
    pub is_binary: bool,
    pub truncated: bool,
    pub unified_diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCommitFileResponse {
    pub root_id: String,
    pub sha: String,
    pub short_sha: String,
    pub path: String,
    pub content: String,
    pub size: u64,
    pub is_binary: bool,
    pub truncated: bool,
    pub encoding: String,
    pub line_ending: WorkspaceLineEnding,
    pub language_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCompareResponse {
    pub root_id: String,
    pub base_sha: String,
    pub head_sha: Option<String>,
    pub head_is_working: bool,
    pub base_commit: WorkspaceGitCommitSummary,
    pub head_commit: Option<WorkspaceGitCommitSummary>,
    pub files: Vec<WorkspaceGitCommitFileChange>,
    pub total_files: usize,
    pub truncated: bool,
    pub stats: WorkspaceGitCommitStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitCompareDiffResponse {
    pub root_id: String,
    pub base_sha: String,
    pub head_sha: Option<String>,
    pub head_is_working: bool,
    pub path: String,
    pub old_path: Option<String>,
    pub status: WorkspaceGitFileStatus,
    pub language_hint: String,
    pub original_exists: bool,
    pub modified_exists: bool,
    pub original_content: String,
    pub modified_content: String,
    pub is_binary: bool,
    pub truncated: bool,
    pub unified_diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitWriteResult {
    pub root_id: String,
    pub operation: String,
    pub summary: String,
    pub output: String,
    pub head_branch: Option<String>,
    pub head_sha: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub in_progress_op: Option<WorkspaceGitInProgressOp>,
    pub conflicted_files: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceGitResetMode {
    Soft,
    Mixed,
    Hard,
}

impl WorkspaceGitResetMode {
    pub fn git_flag(self) -> &'static str {
        match self {
            Self::Soft => "--soft",
            Self::Mixed => "--mixed",
            Self::Hard => "--hard",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Soft => "soft",
            Self::Mixed => "mixed",
            Self::Hard => "hard",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitRemoteItem {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitRemotesResponse {
    pub root_id: String,
    pub remotes: Vec<WorkspaceGitRemoteItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitStashItem {
    pub index: usize,
    pub selector: String,
    pub sha: String,
    pub short_sha: String,
    pub parent_sha: String,
    pub branch_name: Option<String>,
    pub created_at: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitStashesResponse {
    pub root_id: String,
    pub stashes: Vec<WorkspaceGitStashItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitStashDetailResponse {
    pub root_id: String,
    pub index: usize,
    pub selector: String,
    pub sha: String,
    pub short_sha: String,
    pub parent_sha: String,
    pub branch_name: Option<String>,
    pub created_at: String,
    pub message: String,
    pub files: Vec<WorkspaceGitCommitFileChange>,
    pub total_files: usize,
    pub truncated: bool,
    pub stats: WorkspaceGitCommitStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitStashDiffResponse {
    pub root_id: String,
    pub index: usize,
    pub selector: String,
    pub sha: String,
    pub parent_sha: String,
    pub path: String,
    pub old_path: Option<String>,
    pub status: WorkspaceGitFileStatus,
    pub language_hint: String,
    pub original_exists: bool,
    pub modified_exists: bool,
    pub original_content: String,
    pub modified_content: String,
    pub is_binary: bool,
    pub truncated: bool,
    pub unified_diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitTagDetailResponse {
    pub root_id: String,
    pub name: String,
    pub full_name: String,
    pub is_annotated: bool,
    pub target_sha: String,
    pub target_short_sha: String,
    pub tagger_name: Option<String>,
    pub tagger_email: Option<String>,
    pub tagged_at: Option<String>,
    pub message: String,
}
