use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use thiserror::Error;

/// Unified domain/application error with exact HTTP status and error code mapping
/// aligned with `src/conflua/interfaces/http/exception_handlers.py`.
#[derive(Debug, Clone, Error, Serialize, Deserialize)]
#[error("{message}")]
pub struct DomainError {
    pub kind: DomainErrorKind,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Map::is_empty", default)]
    pub extra: Map<String, Value>,
    #[serde(skip, default)]
    pub expose_message_on_5xx: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DomainErrorKind {
    NotFound,
    Conflict,
    InvalidInput,
    Forbidden,
    Unavailable,
    Internal,
}

impl DomainErrorKind {
    pub fn http_status(self) -> u16 {
        match self {
            Self::NotFound => 404,
            Self::Conflict => 409,
            Self::InvalidInput => 422,
            Self::Forbidden => 403,
            Self::Unavailable => 503,
            Self::Internal => 500,
        }
    }
}

impl DomainError {
    pub fn new(kind: DomainErrorKind, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            code: code.into(),
            message: message.into(),
            extra: Map::new(),
            expose_message_on_5xx: false,
        }
    }

    pub fn not_found(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(DomainErrorKind::NotFound, code, message)
    }

    pub fn conflict(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(DomainErrorKind::Conflict, code, message)
    }

    pub fn invalid_input(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(DomainErrorKind::InvalidInput, code, message)
    }

    pub fn forbidden(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(DomainErrorKind::Forbidden, code, message)
    }

    pub fn unavailable(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(DomainErrorKind::Unavailable, code, message)
    }

    pub fn internal(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(DomainErrorKind::Internal, code, message)
    }

    pub fn database_busy() -> Self {
        Self::unavailable("database_busy", "Database is busy. Please try again later.")
            .with_public_5xx_message()
    }

    pub fn with_public_5xx_message(mut self) -> Self {
        self.expose_message_on_5xx = true;
        self
    }

    pub fn with_extra(mut self, key: impl Into<String>, value: Value) -> Self {
        self.extra.insert(key.into(), value);
        self
    }

    pub fn http_status(&self) -> u16 {
        self.kind.http_status()
    }

    /// Build the exact HTTP JSON error envelope returned by Python FastAPI handlers:
    /// `{"code": "...", "error": "...", "requestId": "...", ...extra}`.
    pub fn to_http_body(&self, request_id: &str) -> Value {
        let mut obj = Map::new();
        obj.insert("code".into(), json!(self.code));
        obj.insert("error".into(), json!(self.message));
        obj.insert("requestId".into(), json!(request_id));
        for (k, v) in &self.extra {
            obj.insert(k.clone(), v.clone());
        }
        Value::Object(obj)
    }

    /// Build the sanitized public HTTP JSON error envelope: for `5xx` statuses without explicit
    /// `expose_message_on_5xx`, replaces internal error details with the standard HTTP phrase
    /// (matching Python `error_json_response`).
    pub fn to_public_http_body(&self, request_id: &str) -> Value {
        let status = self.http_status();
        let public_message = if status >= 500 && !self.expose_message_on_5xx {
            match status {
                503 => "Service Unavailable",
                _ => "Internal Server Error",
            }
            .to_string()
        } else {
            self.message.clone()
        };
        let mut obj = Map::new();
        obj.insert("code".into(), json!(self.code));
        obj.insert("error".into(), json!(public_message));
        obj.insert("requestId".into(), json!(request_id));
        for (k, v) in &self.extra {
            obj.insert(k.clone(), v.clone());
        }
        Value::Object(obj)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_kinds_to_exact_http_statuses() {
        assert_eq!(
            DomainError::not_found("room_not_found", "x").http_status(),
            404
        );
        assert_eq!(
            DomainError::conflict("channel_name_conflict", "x").http_status(),
            409
        );
        assert_eq!(
            DomainError::invalid_input("validation_error", "x").http_status(),
            422
        );
        assert_eq!(DomainError::forbidden("forbidden", "x").http_status(), 403);
        assert_eq!(DomainError::database_busy().http_status(), 503);
        assert_eq!(
            DomainError::internal("internal_error", "x").http_status(),
            500
        );
    }

    #[test]
    fn http_body_matches_python_error_envelope() {
        let err = DomainError::conflict("task_dependency_cycle", "任务依赖关系存在循环")
            .with_extra("taskId", json!("t-1"));
        let body = err.to_http_body("req-9");
        assert_eq!(body["code"], "task_dependency_cycle");
        assert_eq!(body["error"], "任务依赖关系存在循环");
        assert_eq!(body["requestId"], "req-9");
        assert_eq!(body["taskId"], "t-1");
    }
}
