use serde::{Deserialize, Serialize};

pub const EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS: u64 = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopExitSessionFailure {
    pub session_id: String,
    pub code: String,
    pub status: String,
    pub bindings: Vec<String>,
}

impl DesktopExitSessionFailure {
    pub fn new(
        session_id: impl Into<String>,
        code: impl Into<String>,
        status: impl Into<String>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            code: code.into(),
            status: status.into(),
            bindings: Vec::new(),
        }
    }
}

/// Port implemented by `T14` to inspect and cleanly close active managed sessions on exit.
pub trait ExitSessionPort: Send + Sync {
    fn active_session_ids(&self) -> Vec<String>;
    fn close_active_sessions(&self) -> Result<Vec<DesktopExitSessionFailure>, String>;
}

#[derive(Debug, Default)]
pub struct NullExitSessionPort;

impl ExitSessionPort for NullExitSessionPort {
    fn active_session_ids(&self) -> Vec<String> {
        Vec::new()
    }

    fn close_active_sessions(&self) -> Result<Vec<DesktopExitSessionFailure>, String> {
        Ok(Vec::new())
    }
}
