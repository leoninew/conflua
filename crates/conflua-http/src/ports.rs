use conflua_domain::domain_error::DomainError;
use serde_json::{json, Value};

/// Extension seam for Stage 3 (`conflua-remote`).
pub trait RemoteAccessPort: Send + Sync {
    fn is_enabled(&self) -> bool;
    fn state(&self) -> Value;
}

/// Default no-op remote access port used when Stage 3 remote access is not mounted.
#[derive(Debug, Default)]
pub struct NoopRemoteAccessPort;

impl RemoteAccessPort for NoopRemoteAccessPort {
    fn is_enabled(&self) -> bool {
        false
    }

    fn state(&self) -> Value {
        json!({
            "enabled": false,
            "connected": false,
            "status": "disabled"
        })
    }
}

/// Extension seam for Stage 4 (`conflua-runtimes`: Codex/Antigravity/Grok/Claude).
pub trait RuntimeAdapterPort: Send + Sync {
    fn list_models(&self, runtime: &str) -> Result<Value, DomainError>;
    fn list_sessions(&self, runtime: &str, cwd: &str) -> Result<Value, DomainError>;
    fn close_session(&self, session_id: &str) -> Result<Value, DomainError>;
}

/// Default no-op runtime adapter port used in Stage 2 core server builds.
#[derive(Debug, Default)]
pub struct NoopRuntimeAdapterPort;

impl RuntimeAdapterPort for NoopRuntimeAdapterPort {
    fn list_models(&self, _runtime: &str) -> Result<Value, DomainError> {
        Ok(json!({ "models": [] }))
    }

    fn list_sessions(&self, _runtime: &str, _cwd: &str) -> Result<Value, DomainError> {
        Ok(json!([]))
    }

    fn close_session(&self, session_id: &str) -> Result<Value, DomainError> {
        Ok(json!({
            "sessionId": session_id,
            "status": "closed"
        }))
    }
}
