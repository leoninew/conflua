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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGitFileChange {
    pub path: String,
    pub old_path: Option<String>,
    pub status: WorkspaceGitFileStatus,
    pub insertions: Option<i64>,
    pub deletions: Option<i64>,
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
