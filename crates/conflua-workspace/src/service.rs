use crate::dto::{
    WorkspaceFileResponse, WorkspaceGitChangesResponse, WorkspaceGitCommitDetailResponse,
    WorkspaceGitCommitDiffResponse, WorkspaceGitCommitFileResponse,
    WorkspaceGitCompareDiffResponse, WorkspaceGitCompareResponse, WorkspaceGitDiffResponse,
    WorkspaceGitLogOptions, WorkspaceGitLogResponse, WorkspaceGitPullMode, WorkspaceGitRefKind,
    WorkspaceGitRefsResponse, WorkspaceGitRemotesResponse, WorkspaceGitResetMode,
    WorkspaceGitRootChanges, WorkspaceGitStashDetailResponse, WorkspaceGitStashDiffResponse,
    WorkspaceGitStashesResponse, WorkspaceGitTagDetailResponse, WorkspaceGitWriteResult,
    WorkspaceRootItem, WorkspaceRootsResponse, WorkspaceSearchResponse, WorkspaceTreeResponse,
};
use crate::errors::WorkspaceFilesError;
use crate::local_files::LocalWorkspaceFileReader;
use crate::local_git::LocalWorkspaceGitReader;
use crate::local_git_history::{
    apply_checked_out_worktrees_to_commit_refs, apply_checked_out_worktrees_to_ref_items,
};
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

    pub fn git_refs(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
    ) -> Result<WorkspaceGitRefsResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        let mut resp = self.git_reader.git_refs(root)?;
        if resp
            .refs
            .iter()
            .any(|item| item.kind == WorkspaceGitRefKind::Local)
        {
            let by_branch = self.git_reader.checked_out_worktrees_by_branch(root, roots);
            apply_checked_out_worktrees_to_ref_items(&mut resp.refs, &by_branch);
        }
        Ok(resp)
    }

    pub fn git_log(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        options: &WorkspaceGitLogOptions<'_>,
    ) -> Result<WorkspaceGitLogResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        let mut resp = self.git_reader.git_log(root, options)?;
        if resp.commits.iter().any(|commit| {
            commit
                .refs
                .iter()
                .any(|item| item.kind == WorkspaceGitRefKind::Local)
        }) {
            let by_branch = self.git_reader.checked_out_worktrees_by_branch(root, roots);
            for commit in &mut resp.commits {
                apply_checked_out_worktrees_to_commit_refs(&mut commit.refs, &by_branch);
            }
        }
        Ok(resp)
    }

    pub fn git_commit_detail(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        sha: &str,
        parent_index: usize,
    ) -> Result<WorkspaceGitCommitDetailResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        let mut resp =
            self.git_reader
                .git_commit_detail(root, sha, parent_index, self.max_git_files)?;
        if resp
            .refs
            .iter()
            .any(|item| item.kind == WorkspaceGitRefKind::Local)
        {
            let by_branch = self.git_reader.checked_out_worktrees_by_branch(root, roots);
            apply_checked_out_worktrees_to_commit_refs(&mut resp.refs, &by_branch);
        }
        Ok(resp)
    }

    pub fn git_commit_diff(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        sha: &str,
        path: &str,
        old_path: Option<&str>,
        parent_index: usize,
    ) -> Result<WorkspaceGitCommitDiffResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_commit_diff(
            root,
            sha,
            path,
            old_path,
            parent_index,
            self.max_file_bytes,
            self.max_unified_diff_chars,
        )
    }

    pub fn git_commit_file(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        sha: &str,
        path: &str,
    ) -> Result<WorkspaceGitCommitFileResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_commit_file(root, sha, path, self.max_file_bytes)
    }

    pub fn git_compare(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        base: &str,
        head: &str,
    ) -> Result<WorkspaceGitCompareResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_compare(root, base, head, self.max_git_files, self.max_file_bytes)
    }

    pub fn git_compare_diff(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        base: &str,
        head: &str,
        path: &str,
        old_path: Option<&str>,
    ) -> Result<WorkspaceGitCompareDiffResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_compare_diff(
            root,
            base,
            head,
            path,
            old_path,
            self.max_file_bytes,
            self.max_unified_diff_chars,
        )
    }

    pub fn git_remotes(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
    ) -> Result<WorkspaceGitRemotesResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_remotes(root)
    }

    pub fn git_stashes(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
    ) -> Result<WorkspaceGitStashesResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_stashes(root)
    }

    pub fn git_stash_detail(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        index: usize,
    ) -> Result<WorkspaceGitStashDetailResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_stash_detail(root, index, self.max_git_files, self.max_file_bytes)
    }

    pub fn git_stash_diff(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        index: usize,
        path: &str,
        old_path: Option<&str>,
    ) -> Result<WorkspaceGitStashDiffResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_stash_diff(
            root,
            index,
            path,
            old_path,
            self.max_file_bytes,
            self.max_unified_diff_chars,
        )
    }

    pub fn git_tag_detail(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        name: &str,
    ) -> Result<WorkspaceGitTagDetailResponse, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_tag_detail(root, name)
    }

    pub fn git_fetch(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        remote: Option<&str>,
        prune: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_fetch(root, remote, prune)
    }

    pub fn git_pull(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        mode: WorkspaceGitPullMode,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_pull(root, mode)
    }

    pub fn git_push(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        remote: Option<&str>,
        set_upstream: bool,
        force_with_lease: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_push(root, remote, set_upstream, force_with_lease)
    }

    pub fn git_stage(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        paths: &[String],
        all: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_stage(root, paths, all)
    }

    pub fn git_unstage(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        paths: &[String],
        all: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_unstage(root, paths, all)
    }

    pub fn git_discard(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        paths: &[String],
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_discard(root, paths)
    }

    pub fn git_commit(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        message: &str,
        amend: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_commit(root, message, amend)
    }

    pub fn git_checkout(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        target_ref: &str,
        detach: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_checkout(root, target_ref, detach)
    }

    pub fn git_create_branch(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        name: &str,
        start_point: Option<&str>,
        checkout: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_create_branch(root, name, start_point, checkout)
    }

    pub fn git_delete_branch(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        name: &str,
        force: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_delete_branch(root, name, force)
    }

    pub fn git_merge(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        target_ref: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_merge(root, target_ref)
    }

    pub fn git_cherry_pick(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        sha: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_cherry_pick(root, sha)
    }

    pub fn git_abort(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_abort(root)
    }

    pub fn git_stash_push(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        message: Option<&str>,
        include_untracked: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_stash_push(root, message, include_untracked)
    }

    pub fn git_stash_apply(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        index: usize,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_stash_apply(root, index)
    }

    pub fn git_stash_pop(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        index: usize,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_stash_pop(root, index)
    }

    pub fn git_stash_drop(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        index: usize,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_stash_drop(root, index)
    }

    pub fn git_stash_branch(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        index: usize,
        name: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_stash_branch(root, index, name)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn git_create_tag(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        name: &str,
        target_sha: Option<&str>,
        annotated: bool,
        message: Option<&str>,
        push: bool,
        remote: Option<&str>,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_create_tag(root, name, target_sha, annotated, message, push, remote)
    }

    pub fn git_delete_tag(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        name: &str,
        delete_remote: bool,
        remote: Option<&str>,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_delete_tag(root, name, delete_remote, remote)
    }

    pub fn git_push_tag(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        name: &str,
        remote: Option<&str>,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_push_tag(root, name, remote)
    }

    pub fn git_rename_branch(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        old_name: &str,
        new_name: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_rename_branch(root, old_name, new_name)
    }

    pub fn git_push_branch(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        name: &str,
        remote: Option<&str>,
        set_upstream: bool,
        force_with_lease: bool,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_push_branch(root, name, remote, set_upstream, force_with_lease)
    }

    pub fn git_delete_remote_branch(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        remote: &str,
        branch: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader
            .git_delete_remote_branch(root, remote, branch)
    }

    pub fn git_revert(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        sha: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_revert(root, sha)
    }

    pub fn git_rebase(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        target_ref: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_rebase(root, target_ref)
    }

    pub fn git_reset(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
        sha: &str,
        mode: WorkspaceGitResetMode,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_reset(root, sha, mode)
    }

    pub fn git_continue(
        &self,
        roots: &[WorkspaceRoot],
        root_id: &str,
    ) -> Result<WorkspaceGitWriteResult, WorkspaceFilesError> {
        let root = resolve_workspace_root(roots, root_id)?;
        self.git_reader.git_continue(root)
    }
}
