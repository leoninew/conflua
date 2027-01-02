use serde_json::Value;
use thiserror::Error;

/// Classified error raised by workspace file and Git operations.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("{message}")]
pub struct WorkspaceFilesError {
    pub message: String,
    pub code: &'static str,
    pub status_code: u16,
    pub details: Option<Value>,
}

impl WorkspaceFilesError {
    pub fn new(message: impl Into<String>, code: &'static str, status_code: u16) -> Self {
        Self {
            message: message.into(),
            code,
            status_code,
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn invalid_path(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_path_invalid", 422)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_path_forbidden", 403)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_file_not_found", 404)
    }

    pub fn root_not_found(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_root_not_found", 404)
    }

    pub fn root_unavailable(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_root_unavailable", 404)
    }

    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_permission_denied", 403)
    }

    pub fn io_error(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_io_error", 422)
    }

    pub fn validation_error(message: impl Into<String>) -> Self {
        Self::new(message, "validation_error", 422)
    }

    pub fn not_git_repo(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_not_git_repo", 422)
    }

    pub fn invalid_git_ref(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_invalid_ref", 422)
    }

    pub fn git_ref_not_found(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_ref_not_found", 404)
    }

    pub fn git_commit_not_found(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_commit_not_found", 404)
    }

    pub fn git_stash_not_found(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_stash_not_found", 404)
    }

    pub fn git_tag_exists(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_tag_exists", 409)
    }

    pub fn git_conflict(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_conflict", 409)
    }

    pub fn git_non_fast_forward(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_non_fast_forward", 409)
    }

    pub fn git_detached_head(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_detached_head", 409)
    }

    pub fn git_dirty_worktree(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_dirty_worktree", 409)
    }

    pub fn git_branch_exists(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_branch_exists", 409)
    }

    pub fn git_branch_checked_out(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_branch_checked_out", 409)
    }

    pub fn git_branch_unmerged(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_branch_unmerged", 409)
    }

    pub fn git_no_op_in_progress(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_no_op_in_progress", 409)
    }

    pub fn git_merge_commit_unsupported(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_merge_commit_unsupported", 422)
    }

    pub fn git_no_upstream(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_no_upstream", 422)
    }

    pub fn git_remote_required(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_remote_required", 422)
    }

    pub fn git_nothing_to_commit(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_nothing_to_commit", 422)
    }

    pub fn git_command_failed(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_command_failed", 422)
    }

    pub fn git_failed(message: impl Into<String>) -> Self {
        Self::new(message, "workspace_git_failed", 502)
    }
}
