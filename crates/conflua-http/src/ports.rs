use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use conflua_domain::domain_error::DomainError;
use conflua_runtimes::agent_setup::AgentSetupService;
use conflua_runtimes::terminal::TerminalHub;
use conflua_runtimes::traits::{DeliveryRequest, PromptMode};
use serde_json::{json, Value};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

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
    fn remember_session_runtime(&self, _session_id: &str, _runtime: &str) {}

    fn remember_session_prompt_mode(&self, _session_id: &str, _mode: PromptMode) {}

    fn list_models<'a>(
        &'a self,
        runtime: &'a str,
        session_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>>;

    fn list_session_models<'a>(
        &'a self,
        runtime: &'a str,
        include_all: bool,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let _ = include_all;
        Box::pin(async move {
            let val = self.list_models(runtime, None).await?;
            Ok(val.get("models").cloned().unwrap_or_else(|| {
                if val.is_array() {
                    val
                } else {
                    json!([])
                }
            }))
        })
    }

    fn member_model_catalog<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        _cwd: &'a str,
        stored_model: Option<&'a str>,
        stored_provider: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        let provider = stored_provider.unwrap_or(runtime).to_string();
        let current_model = stored_model.map(ToOwned::to_owned);
        Box::pin(async move {
            let val = self.list_models(runtime, Some(&sid)).await?;
            let models = val.get("models").cloned().unwrap_or_else(|| {
                if val.is_array() {
                    val
                } else {
                    json!([])
                }
            });
            Ok(json!({
                "sessionId": sid,
                "provider": provider,
                "currentModel": current_model,
                "currentModelDisplayName": Value::Null,
                "currentReasoningEffort": Value::Null,
                "currentModelReasoningEfforts": [],
                "models": models,
            }))
        })
    }

    fn member_model_catalog_with_effort<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        cwd: &'a str,
        stored_model: Option<&'a str>,
        stored_provider: Option<&'a str>,
        _stored_reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.member_model_catalog(runtime, session_id, cwd, stored_model, stored_provider)
    }

    fn update_member_model<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        _cwd: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let _ = runtime;
        self.update_session_model(session_id, model, reasoning_effort)
    }

    fn list_sessions<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>>;

    fn find_session<'a>(
        &'a self,
        _session_id: &'a str,
        _runtime: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
        Box::pin(async { Ok(None) })
    }

    /// Inspect a session for binding / verification, propagating runtime errors
    /// (unlike swallow-on-error lookups). Defaults to `find_session`.
    fn inspect_session<'a>(
        &'a self,
        session_id: &'a str,
        runtime: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
        self.find_session(session_id, runtime)
    }

    /// Return the subset of `session_ids` that are currently connected/usable on their runtime.
    /// Defaults to treating all IDs as connected for mock/noop adapters.
    fn connected_sessions<'a>(
        &'a self,
        session_ids: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, DomainError>> {
        let ids: HashSet<String> = session_ids.iter().cloned().collect();
        Box::pin(async move { Ok(ids) })
    }

    /// Resolve the remembered runtime name for a session ID if known in-memory.
    fn resolve_session_runtime(&self, _session_id: &str) -> Option<String> {
        None
    }

    /// Delete a queued submission in the configured Codex daemon/runtime.
    fn delete_codex_queued_submission<'a>(
        &'a self,
        _session_id: &'a str,
        _submission_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async {
            Err(DomainError::unavailable(
                "codex_daemon_unavailable",
                "Service Unavailable",
            ))
        })
    }

    /// Return IDs of currently active runtime-managed sessions (for desktop exit check).
    fn active_managed_session_ids<'a>(&'a self) -> BoxFuture<'a, Result<Vec<String>, DomainError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn create_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>>;

    fn create_direct_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.create_session(runtime, cwd, model, effort)
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>>;

    fn resume_session_with_effort<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
        _preferred_reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.resume_session(session_id, cwd)
    }

    fn resume_direct_session<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
        preferred_reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.resume_session_with_effort(session_id, cwd, preferred_reasoning_effort)
    }

    fn deliver_direct<'a>(
        &'a self,
        _request: DeliveryRequest,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async {
            Err(DomainError::unavailable(
                "runtime_unavailable",
                "Runtime adapter is not enabled for direct delivery",
            ))
        })
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>>;

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>>;

    /// Fast-path close used when removing members, groups, channels, or rooms.
    /// Defaults to [`Self::close_session`] so existing mocks remain compatible.
    fn close_session_on_removal<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.close_session(session_id)
    }

    fn rename_session<'a>(
        &'a self,
        _session_id: &'a str,
        _name: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async {
            Err(DomainError::unavailable(
                "codex_unavailable",
                "无法连接 Codex 共享 daemon，请稍后重试",
            ))
        })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>>;

    fn list_member_mcp<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>>;

    fn list_member_mcp_for_runtime<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.remember_session_runtime(session_id, runtime);
        self.list_member_mcp(session_id)
    }

    fn list_channel_skills<'a>(&'a self, cwd: &'a str)
        -> BoxFuture<'a, Result<Value, DomainError>>;

    fn list_channel_skills_for_runtimes<'a>(
        &'a self,
        cwd: &'a str,
        _runtimes: &'a [String],
        _force_reload: bool,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.list_channel_skills(cwd)
    }

    fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>>;

    fn terminal_hub(&self) -> Option<TerminalHub> {
        None
    }

    fn prepare_terminal<'a>(
        &'a self,
        _runtime: &'a str,
        _session_id: &'a str,
    ) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }

    fn agent_setup(&self) -> Option<Arc<AgentSetupService>> {
        None
    }

    fn invalidate_agent_setup_cache(&self) {}

    fn wake_dispatcher(&self) {}
}

/// Default no-op runtime adapter port used when live runtimes are not mounted.
#[derive(Debug, Default)]
pub struct NoopRuntimeAdapterPort;

impl RuntimeAdapterPort for NoopRuntimeAdapterPort {
    fn list_models<'a>(
        &'a self,
        _runtime: &'a str,
        _session_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "models": [] })) })
    }

    fn list_sessions<'a>(
        &'a self,
        _runtime: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!([])) })
    }

    fn create_session<'a>(
        &'a self,
        runtime: &'a str,
        _cwd: &'a str,
        _model: Option<&'a str>,
        _effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let rt = runtime.to_string();
        Box::pin(async move {
            Err(DomainError::unavailable(
                "runtime_unavailable",
                format!("Runtime adapter is not enabled for {rt}"),
            ))
        })
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "resumed" })) })
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move {
            Ok(json!({
                "sessionId": sid,
                "status": "not_running",
                "turnId": Value::Null,
            }))
        })
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        let m = model.map(ToOwned::to_owned);
        let e = reasoning_effort.map(ToOwned::to_owned);
        Box::pin(async move {
            Ok(json!({
                "sessionId": sid,
                "provider": "codex",
                "currentModel": m,
                "currentModelDisplayName": Value::Null,
                "currentReasoningEffort": e,
                "currentModelReasoningEfforts": [],
                "models": [],
            }))
        })
    }

    fn list_member_mcp<'a>(
        &'a self,
        _session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "servers": [] })) })
    }

    fn list_channel_skills<'a>(
        &'a self,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "skills": [] })) })
    }

    fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async {
            Err(DomainError::unavailable(
                "codex_daemon_unavailable",
                "Service Unavailable",
            ))
        })
    }
}
