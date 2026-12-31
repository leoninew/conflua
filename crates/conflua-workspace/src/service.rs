use crate::dto::{
    WorkspaceFileResponse, WorkspaceGitChangesResponse, WorkspaceGitDiffResponse,
    WorkspaceGitRootChanges, WorkspaceRootItem, WorkspaceRootsResponse, WorkspaceSearchResponse,
    WorkspaceTreeResponse,
};
use crate::errors::WorkspaceFilesError;
use crate::local_files::LocalWorkspaceFileReader;
use crate::local_git::LocalWorkspaceGitReader;
use crate::models::{resolve_workspace_root, GitWorktreeInfo, WorkspaceRawImage, WorkspaceRoot};
use crate::path_policy::{
    DEFAULT_FILE_MAX_BYTES, DEFAULT_GIT_MAX_FILES, DEFAULT_RAW_IMAGE_MAX_BYTES,
    DEFAULT_SEARCH_LIMIT, DEFAULT_SEARCH_TIMEOUT_SECONDS, DEFAULT_TREE_LIMIT,
    DEFAULT_UNIFIED_DIFF_MAX_CHARS,
};

/// Read-only orchestration service for room-scoped multi-root workspace browsing and Git.
#[derive(Debug, Clone)]
pub struct WorkspaceFilesService {
    file_reader: LocalWorkspaceFileReader,
    git_reader: LocalWorkspaceGitReader,
    max_file_bytes: usize,
    max_raw_image_bytes: u64,
    search_timeout_seconds: f64,
    max_git_files: usize,
    max_unified_diff_chars: usize,
}

impl Default for WorkspaceFilesService {
    fn default() -> Self {
        Self::new(
            LocalWorkspaceFileReader::default(),
            LocalWorkspaceGitReader::default(),
        )
    }
}

impl WorkspaceFilesService {
    pub fn new(file_reader: LocalWorkspaceFileReader, git_reader: LocalWorkspaceGitReader) -> Self {
        Self {
            file_reader,
            git_reader,
            max_file_bytes: DEFAULT_FILE_MAX_BYTES,
            max_raw_image_bytes: DEFAULT_RAW_IMAGE_MAX_BYTES,
            search_timeout_seconds: DEFAULT_SEARCH_TIMEOUT_SECONDS,
            max_git_files: DEFAULT_GIT_MAX_FILES,
            max_unified_diff_chars: DEFAULT_UNIFIED_DIFF_MAX_CHARS,
        }
    }

    pub fn with_limits(
        mut self,
        max_file_bytes: usize,
        max_raw_image_bytes: u64,
        search_timeout_seconds: f64,
        max_git_files: usize,
        max_unified_diff_chars: usize,
    ) -> Self {
        self.max_file_bytes = max_file_bytes;
        self.max_raw_image_bytes = max_raw_image_bytes;
        self.search_timeout_seconds = search_timeout_seconds;
        self.max_git_files = max_git_files;
        self.max_unified_diff_chars = max_unified_diff_chars;
        self
    }

    pub fn discover_git_worktrees(&self, root_path: &str) -> Vec<GitWorktreeInfo> {
        self.git_reader.list_worktrees(root_path)
    }

    pub fn list_roots(&self, room_id: &str, roots: &[WorkspaceRoot]) -> WorkspaceRootsResponse {
        let items = roots
            .iter()
            .map(|root| {
                let (is_git_repo, branch) = if root.is_git_repo {
                    (true, root.branch.clone())
                } else {
                    self.git_reader.probe_root(&root.path)
                };
                WorkspaceRootItem {
                    root_id: root.root_id.clone(),
                    kind: root.kind,
                    label: root.label.clone(),
                    branch,
                    channel_id: root.channel_id.clone(),
                    channel_name: root.channel_name.clone(),
                    path: root.path.clone(),
                    is_git_repo,
                }
            })
            .collect();
        WorkspaceRootsResponse {
            room_id: room_id.to_string(),
            roots: items,
        }
    }

    pub fn tree(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        path: &str,
        include_hidden: bool,
        limit: Option<usize>,
    ) -> Result<WorkspaceTreeResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.file_reader.list_tree(
            root,
            path,
            include_hidden,
            limit.unwrap_or(DEFAULT_TREE_LIMIT),
        )
    }

    pub fn search(
        &self,
        roots: &[WorkspaceRoot],
        query: &str,
        root_id: Option<&str>,
        limit: Option<usize>,
    ) -> Result<WorkspaceSearchResponse, WorkspaceFilesError> {
        let owned_target;
        let targets: &[WorkspaceRoot] = match root_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(rid) => {
                owned_target = [resolve_workspace_root(roots, rid)?.clone()];
                &owned_target
            }
            None => roots,
        };
        Ok(self.file_reader.search_paths(
            targets,
            query,
            limit.unwrap_or(DEFAULT_SEARCH_LIMIT),
            self.search_timeout_seconds,
        ))
    }

    pub fn read_file(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        path: &str,
    ) -> Result<WorkspaceFileResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.file_reader.read_file(root, path, self.max_file_bytes)
    }

    pub fn read_raw_image(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        path: &str,
    ) -> Result<WorkspaceRawImage, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.file_reader
            .read_raw_image(root, path, self.max_raw_image_bytes)
    }

    pub fn git_changes(
        &self,
        room_id: &str,
        roots: &[WorkspaceRoot],
        root_id: Option<&str>,
    ) -> Result<WorkspaceGitChangesResponse, WorkspaceFilesError> {
        let owned_target;
        let targets: &[WorkspaceRoot] = match root_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(rid) => {
                owned_target = [resolve_workspace_root(roots, rid)?.clone()];
                &owned_target
            }
            None => roots,
        };
        let root_results: Vec<WorkspaceGitRootChanges> = if targets.len() <= 1 {
            let mut single = Vec::with_capacity(targets.len());
            for root in targets {
                single.push(self.git_reader.changes(root, self.max_git_files)?);
            }
            single
        } else {
            use std::sync::atomic::{AtomicUsize, Ordering};
            use std::sync::Mutex;

            let worker_count = targets.len().min(4);
            let next_idx = AtomicUsize::new(0);
            let slots: Mutex<Vec<Option<Result<WorkspaceGitRootChanges, WorkspaceFilesError>>>> =
                Mutex::new((0..targets.len()).map(|_| None).collect());

            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    let reader = &self.git_reader;
                    let max_files = self.max_git_files;
                    let next_idx = &next_idx;
                    let slots = &slots;
                    scope.spawn(move || loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        if idx >= targets.len() {
                            break;
                        }
                        let res = reader.changes(&targets[idx], max_files);
                        let mut guard = slots.lock().unwrap_or_else(|e| e.into_inner());
                        guard[idx] = Some(res);
                    });
                }
            });

            let mut out = Vec::with_capacity(targets.len());
            let mut guard = slots.into_inner().unwrap_or_else(|e| e.into_inner());
            for res in guard.drain(..).flatten() {
                out.push(res?);
            }
            out
        };
        let total_count = root_results.iter().map(|c| c.files.len()).sum();
        Ok(WorkspaceGitChangesResponse {
            room_id: room_id.to_string(),
            total_count,
            roots: root_results,
        })
    }

    pub fn git_diff(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        path: &str,
    ) -> Result<WorkspaceGitDiffResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .diff(root, path, self.max_file_bytes, self.max_unified_diff_chars)
    }
}
