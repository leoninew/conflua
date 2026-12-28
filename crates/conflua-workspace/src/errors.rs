use thiserror::Error;

/// Classified error raised by read-only workspace file and Git operations.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("{message}")]
pub struct WorkspaceFilesError {
    pub message: String,
    pub code: &'static str,
    pub status_code: u16,
}

impl WorkspaceFilesError {
    pub fn new(message: impl Into<String>, code: &'static str, status_code: u16) -> Self {
        Self {
            message: message.into(),
            code,
            status_code,
        }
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
}
