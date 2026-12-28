use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum ClaudeError {
    #[error("{0}")]
    Configuration(String),
    #[error("{0}")]
    Disconnected(String),
    #[error("{0}")]
    Rejected(String),
    #[error("{0}")]
    Timeout(String),
    #[error("{message}")]
    Unavailable {
        message: String,
        code: &'static str,
        recovery: Option<&'static str>,
    },
}

impl ClaudeError {
    pub fn login_required() -> Self {
        Self::Unavailable {
            message: "Claude Code 认证失败，请检查 CLI 登录状态".to_string(),
            code: "session_model_unavailable",
            recovery: Some("check_claude_login"),
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::Configuration(_) => "session_model_unavailable",
            Self::Disconnected(_) => "claude_disconnected",
            Self::Rejected(_) => "claude_rejected",
            Self::Timeout(_) => "claude_timeout",
            Self::Unavailable { code, .. } => code,
        }
    }
}
