use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use conflua_domain::domain_error::DomainError;
use conflua_runtimes::agent_setup::AgentSetupService;
use conflua_runtimes::manager::RuntimeManager;
use conflua_runtimes::terminal::TerminalHub;
use conflua_runtimes::traits::{RuntimeError, RuntimeKind, SessionStatus};
use serde_json::{json, Value};

use crate::ports::{BoxFuture, RuntimeAdapterPort};
use crate::state::ExternalSessionTracker;

fn adapter_external_trackers() -> &'static Mutex<HashMap<usize, ExternalSessionTracker>> {
    static REGISTRY: OnceLock<Mutex<HashMap<usize, ExternalSessionTracker>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn register_adapter_external_sessions(ptr: usize, tracker: ExternalSessionTracker) {
    if let Ok(mut guard) = adapter_external_trackers().lock() {
        guard.insert(ptr, tracker);
    }
}

fn unregister_adapter_external_sessions(ptr: usize) {
    if let Ok(mut guard) = adapter_external_trackers().lock() {
        guard.remove(&ptr);
    }
}

pub(crate) fn lookup_adapter_external_sessions(ptr: usize) -> Option<ExternalSessionTracker> {
    adapter_external_trackers()
        .lock()
        .ok()
        .and_then(|guard| guard.get(&ptr).cloned())
}

fn extract_conflua_code(data: &Option<Value>) -> Option<&str> {
    data.as_ref()
        .and_then(|v| v.get("confluaCode"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn runtime_unavailable_code(kind: RuntimeKind) -> &'static str {
    match kind {
        RuntimeKind::Codex => "codex_daemon_unavailable",
        RuntimeKind::Antigravity => "antigravity_unavailable",
        RuntimeKind::Grok => "grok_unavailable",
        RuntimeKind::Claude => "runtime_unavailable",
    }
}

fn map_model_list_error(kind: RuntimeKind, err: RuntimeError) -> DomainError {
    match err {
        RuntimeError::Configuration { .. } | RuntimeError::Process { .. } => {
            DomainError::unavailable(
                "session_model_unavailable",
                "无法启动智能体 CLI，请检查配置的可执行文件路径和执行权限",
            )
            .with_extra("recovery", json!(format!("check_{}_cli", kind.as_str())))
        }
        _ => DomainError::unavailable("session_model_unavailable", "无法读取新会话模型"),
    }
}

fn map_model_catalog_error(kind: RuntimeKind, err: RuntimeError) -> DomainError {
    match err {
        RuntimeError::RpcRejected { message, data, .. } => {
            let code = extract_conflua_code(&data).unwrap_or("session_model_target_unavailable");
            DomainError::conflict(code, message)
        }
        RuntimeError::Configuration { .. } | RuntimeError::Process { .. } => {
            DomainError::unavailable(
                "session_model_unavailable",
                "无法启动智能体 CLI，请检查配置的可执行文件路径和执行权限",
            )
            .with_extra("recovery", json!(format!("check_{}_cli", kind.as_str())))
        }
        _ => DomainError::unavailable("session_model_unavailable", "无法读取会话模型"),
    }
}

fn map_model_update_error(kind: RuntimeKind, err: RuntimeError) -> DomainError {
    match err {
        RuntimeError::RpcRejected { message, data, .. } => {
            let code = extract_conflua_code(&data).unwrap_or("session_model_update_rejected");
            DomainError::conflict(code, message)
        }
        RuntimeError::SubmissionUnknown { message, .. } => {
            DomainError::unavailable("session_model_update_unknown", message)
        }
        RuntimeError::Configuration { .. } | RuntimeError::Process { .. } => {
            DomainError::unavailable(
                "session_model_unavailable",
                "无法启动智能体 CLI，请检查配置的可执行文件路径和执行权限",
            )
            .with_extra("recovery", json!(format!("check_{}_cli", kind.as_str())))
        }
        _ => DomainError::unavailable("session_model_unavailable", "无法读取会话模型"),
    }
}

fn map_create_session_error(kind: RuntimeKind, err: RuntimeError) -> DomainError {
    match err {
        RuntimeError::RpcRejected { message, data, .. } => {
            let code = extract_conflua_code(&data).unwrap_or("session_create_rejected");
            let msg = if message.trim().is_empty() {
                "运行时拒绝创建会话".to_string()
            } else {
                message
            };
            DomainError::conflict(code, msg)
        }
        RuntimeError::Configuration { message, .. } => {
            DomainError::conflict(runtime_unavailable_code(kind), message)
        }
        _ => DomainError::unavailable(
            "session_create_unknown",
            "会话创建结果待确认，请先查询会话，不要重复创建",
        )
        .with_extra("outcome", json!("unknown"))
        .with_extra("sessionId", Value::Null)
        .with_extra("recovery", json!("list_sessions")),
    }
}

fn map_interrupt_error(err: RuntimeError) -> DomainError {
    match err {
        RuntimeError::RpcRejected {
            code,
            message,
            data,
            ..
        } => {
            let mapped_code = extract_conflua_code(&data).unwrap_or(if code == -32601 {
                "session_interrupt_unsupported"
            } else {
                "session_interrupt_rejected"
            });
            DomainError::conflict(mapped_code, message)
        }
        RuntimeError::SubmissionUnknown { message, .. } => {
            DomainError::unavailable("session_interrupt_unknown", message)
        }
        RuntimeError::SessionUnavailable { message, .. } => {
            DomainError::conflict("session_unavailable", message)
        }
        _ => DomainError::unavailable(
            "session_metadata_unavailable",
            "无法读取会话信息，请刷新后重试",
        ),
    }
}

fn map_close_session_error(err: RuntimeError) -> DomainError {
    match err {
        RuntimeError::SessionUnavailable { message, .. } => {
            let lower = message.to_ascii_lowercase();
            if lower.contains("not found")
                || lower.contains("no rollout found")
                || lower.contains("does not exist")
                || lower.contains("unknown thread")
                || lower.contains("不存在")
            {
                DomainError::conflict("session_not_found", message)
            } else {
                DomainError::unavailable("session_close_unknown", message)
            }
        }
        RuntimeError::RpcRejected {
            code: -32601,
            message,
            ..
        } => DomainError::conflict("session_close_unsupported", message),
        RuntimeError::RpcRejected { message, .. } => {
            DomainError::conflict("session_close_rejected", message)
        }
        RuntimeError::Configuration { runtime, message } => {
            let kind = RuntimeKind::parse(&runtime).unwrap_or(RuntimeKind::Codex);
            DomainError::conflict(runtime_unavailable_code(kind), message)
        }
        RuntimeError::SubmissionUnknown { message, .. } => {
            let code = if message.contains("无法确认") {
                "session_close_unconfirmed"
            } else {
                "session_close_unknown"
            };
            DomainError::unavailable(code, message)
        }
        other => DomainError::unavailable("session_close_unknown", other.to_string()),
    }
}

fn map_runtime_error(err: RuntimeError) -> DomainError {
    match err {
        RuntimeError::Configuration { message, .. } => {
            DomainError::invalid_input("runtime_configuration_error", message)
        }
        RuntimeError::SessionUnavailable { message, .. } => {
            DomainError::unavailable("session_unavailable", message)
        }
        RuntimeError::DeliveryRejected { message, .. } => {
            DomainError::invalid_input("delivery_rejected", message)
        }
        RuntimeError::DeliveryDeferred { message, .. } => {
            DomainError::unavailable("delivery_deferred", message)
        }
        RuntimeError::Timeout { operation, .. } => {
            DomainError::unavailable("runtime_timeout", format!("Timed out during {operation}"))
        }
        RuntimeError::RpcRejected { message, .. } => {
            DomainError::unavailable("runtime_rpc_rejected", message)
        }
        RuntimeError::Disconnected { message, .. }
        | RuntimeError::SubmissionUnknown { message, .. }
        | RuntimeError::Process { message, .. } => {
            DomainError::unavailable("runtime_unavailable", message)
        }
    }
}

fn parse_runtime(raw: &str) -> Result<RuntimeKind, DomainError> {
    RuntimeKind::parse(raw).ok_or_else(|| {
        DomainError::invalid_input("invalid_runtime", format!("Unsupported runtime: {raw}"))
    })
}

/// Live `RuntimeAdapterPort` backed by `conflua_runtimes::RuntimeManager`.
pub struct LiveRuntimeAdapter {
    manager: Arc<RuntimeManager>,
    agent_setup: Arc<AgentSetupService>,
    pub(super) dispatcher_wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    external_sessions: ExternalSessionTracker,
}

impl LiveRuntimeAdapter {
    pub fn new(manager: Arc<RuntimeManager>) -> Self {
        Self::new_with_external_sessions(manager, ExternalSessionTracker::default())
    }

    pub fn new_with_external_sessions(
        manager: Arc<RuntimeManager>,
        external_sessions: ExternalSessionTracker,
    ) -> Self {
        let agent_setup = Arc::new(manager.agent_setup().clone());
        Self {
            manager,
            agent_setup,
            dispatcher_wake: Mutex::new(None),
            external_sessions,
        }
    }

    pub fn manager(&self) -> &Arc<RuntimeManager> {
        &self.manager
    }

    pub fn external_sessions(&self) -> &ExternalSessionTracker {
        &self.external_sessions
    }

    pub fn set_dispatcher_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut guard) = self.dispatcher_wake.lock() {
            *guard = Some(wake);
        }
    }
}

impl Drop for LiveRuntimeAdapter {
    fn drop(&mut self) {
        unregister_adapter_external_sessions(self as *const Self as *const () as usize);
    }
}

impl RuntimeAdapterPort for LiveRuntimeAdapter {
    fn remember_session_runtime(&self, session_id: &str, runtime: &str) {
        if let Some(kind) = RuntimeKind::parse(runtime) {
            self.manager.remember_session_runtime(session_id, kind);
        }
    }

    fn remember_session_prompt_mode(
        &self,
        session_id: &str,
        mode: conflua_runtimes::traits::PromptMode,
    ) {
        self.manager.remember_session_prompt_mode(session_id, mode);
    }

    fn list_models<'a>(
        &'a self,
        runtime: &'a str,
        session_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let models = self
                .manager
                .list_models(kind, session_id)
                .await
                .map_err(map_runtime_error)?;
            Ok(json!({ "models": models }))
        })
    }

    fn list_session_models<'a>(
        &'a self,
        runtime: &'a str,
        include_all: bool,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let models = self
                .manager
                .list_session_model_options(kind, include_all)
                .await
                .map_err(|err| map_model_list_error(kind, err))?;
            Ok(serde_json::to_value(models).unwrap_or_else(|_| json!([])))
        })
    }

    fn member_model_catalog<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        cwd: &'a str,
        stored_model: Option<&'a str>,
        stored_provider: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.member_model_catalog_with_effort(
            runtime,
            session_id,
            cwd,
            stored_model,
            stored_provider,
            None,
        )
    }

    fn member_model_catalog_with_effort<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        cwd: &'a str,
        stored_model: Option<&'a str>,
        stored_provider: Option<&'a str>,
        stored_reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd);
            let catalog = self
                .manager
                .model_catalog_with_effort(
                    kind,
                    session_id,
                    cwd_opt,
                    stored_model,
                    stored_provider,
                    stored_reasoning_effort,
                )
                .await
                .map_err(|err| map_model_catalog_error(kind, err))?;
            Ok(serde_json::to_value(catalog).unwrap_or_else(|_| json!({})))
        })
    }

    fn update_member_model<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd);
            let catalog = self
                .manager
                .update_member_model_catalog(kind, session_id, cwd_opt, model, reasoning_effort)
                .await
                .map_err(|err| map_model_update_error(kind, err))?;
            Ok(serde_json::to_value(catalog).unwrap_or_else(|_| json!({})))
        })
    }

    fn list_sessions<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd);
            let sessions = self
                .manager
                .list_sessions(kind, cwd_opt)
                .await
                .map_err(|_| {
                    DomainError::unavailable(
                        "session_metadata_unavailable",
                        "无法读取会话信息，请刷新后重试",
                    )
                })?;
            Ok(serde_json::to_value(sessions).unwrap_or_else(|_| json!([])))
        })
    }

    fn find_session<'a>(
        &'a self,
        session_id: &'a str,
        runtime: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
        Box::pin(async move {
            let kind = match runtime {
                Some(raw) => Some(parse_runtime(raw)?),
                None => None,
            };
            let found = self
                .manager
                .find_session(session_id, kind)
                .await
                .map_err(|_| {
                    DomainError::unavailable(
                        "session_metadata_unavailable",
                        "无法读取会话信息，请刷新后重试",
                    )
                })?;
            Ok(found.map(|info| serde_json::to_value(&info).unwrap_or_else(|_| json!({}))))
        })
    }

    fn inspect_session<'a>(
        &'a self,
        session_id: &'a str,
        runtime: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
        self.find_session(session_id, runtime)
    }

    fn connected_sessions<'a>(
        &'a self,
        session_ids: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, DomainError>> {
        Box::pin(async move {
            self.manager
                .connected_sessions(session_ids)
                .await
                .map_err(|_| {
                    DomainError::unavailable(
                        "session_metadata_unavailable",
                        "无法读取会话信息，请刷新后重试",
                    )
                })
        })
    }

    fn resolve_session_runtime(&self, session_id: &str) -> Option<String> {
        self.manager
            .known_runtime_for_session(session_id)
            .map(|k| k.as_str().to_string())
    }

    fn delete_codex_queued_submission<'a>(
        &'a self,
        session_id: &'a str,
        submission_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            match self
                .manager
                .codex_delete_queued_submission(session_id, submission_id)
                .await
            {
                Ok(deleted) => Ok(json!({ "deleted": deleted })),
                Err(RuntimeError::RpcRejected { message, .. }) => {
                    Err(DomainError::conflict("queue_delete_rejected", message))
                }
                Err(_) => Err(DomainError::unavailable(
                    "codex_daemon_unavailable",
                    "Service Unavailable",
                )),
            }
        })
    }

    fn active_managed_session_ids<'a>(&'a self) -> BoxFuture<'a, Result<Vec<String>, DomainError>> {
        Box::pin(async move { Ok(self.manager.active_managed_session_ids()) })
    }

    fn create_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let session = self
                .manager
                .create_session(kind, cwd, model, effort)
                .await
                .map_err(|err| map_create_session_error(kind, err))?;
            Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({})))
        })
    }

    fn create_direct_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let session = self
                .manager
                .create_session_with_options(
                    kind,
                    cwd,
                    model,
                    effort,
                    conflua_runtimes::traits::SessionCreateOptions::direct(),
                )
                .await
                .map_err(|err| map_create_session_error(kind, err))?;
            Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({})))
        })
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.resume_session_with_effort(session_id, cwd, None)
    }

    fn resume_session_with_effort<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
        preferred_reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let session = self
                .manager
                .resume_session_detailed_with_effort(session_id, cwd, preferred_reasoning_effort)
                .await
                .map_err(|err| {
                    let mut dom = if err.is_conflict {
                        DomainError::conflict(err.code, err.message)
                    } else {
                        DomainError::unavailable(err.code, err.message)
                    };
                    if let Some(outcome) = err.outcome {
                        dom = dom.with_extra("outcome", json!(outcome));
                    }
                    dom = dom.with_extra("phase", json!(err.phase));
                    dom = dom.with_extra("sessionId", json!(err.session_id));
                    if let Some(recovery) = err.recovery {
                        dom = dom.with_extra("recovery", json!(recovery));
                    }
                    if err.unarchived {
                        dom = dom.with_extra("unarchived", json!(true));
                    }
                    dom
                })?;
            Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({})))
        })
    }

    fn resume_direct_session<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
        preferred_reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let session = self
                .manager
                .resume_session_detailed_with_options(
                    session_id,
                    cwd,
                    preferred_reasoning_effort,
                    conflua_runtimes::traits::SessionCreateOptions::direct(),
                )
                .await
                .map_err(|err| {
                    let mut dom = if err.is_conflict {
                        DomainError::conflict(err.code, err.message)
                    } else {
                        DomainError::unavailable(err.code, err.message)
                    };
                    if let Some(outcome) = err.outcome {
                        dom = dom.with_extra("outcome", json!(outcome));
                    }
                    dom = dom.with_extra("phase", json!(err.phase));
                    dom = dom.with_extra("sessionId", json!(err.session_id));
                    if let Some(recovery) = err.recovery {
                        dom = dom.with_extra("recovery", json!(recovery));
                    }
                    if err.unarchived {
                        dom = dom.with_extra("unarchived", json!(true));
                    }
                    dom
                })?;
            Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({})))
        })
    }

    fn deliver_direct<'a>(
        &'a self,
        request: conflua_runtimes::traits::DeliveryRequest,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let receipt = self
                .manager
                .deliver(&request)
                .await
                .map_err(|err| match err {
                    RuntimeError::RpcRejected { message, .. } => {
                        DomainError::conflict("direct_delivery_rejected", message)
                    }
                    RuntimeError::Configuration { message, .. } => {
                        DomainError::invalid_input("direct_delivery_invalid", message)
                    }
                    other => DomainError::unavailable("direct_delivery_failed", other.to_string()),
                })?;
            Ok(serde_json::to_value(receipt).unwrap_or_else(|_| json!({})))
        })
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let res = self
                .manager
                .interrupt(session_id)
                .await
                .map_err(map_interrupt_error)?;
            let status = if res.interrupted {
                "interrupted"
            } else {
                "not_running"
            };
            Ok(json!({
                "status": status,
                "turnId": res.detail,
            }))
        })
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            self.manager
                .close_session(session_id)
                .await
                .map_err(map_close_session_error)?;
            Ok(json!({
                "sessionId": session_id,
                "status": "closed"
            }))
        })
    }

    fn close_session_on_removal<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            self.manager
                .close_session_on_removal(session_id)
                .await
                .map_err(map_close_session_error)?;
            Ok(json!({
                "sessionId": session_id,
                "status": "closed"
            }))
        })
    }

    fn rename_session<'a>(
        &'a self,
        session_id: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let info = self
                .manager
                .rename_session(session_id, name)
                .await
                .map_err(|err| match err {
                    RuntimeError::Configuration { message, .. } => {
                        DomainError::invalid_input("session_rename_unsupported", message)
                    }
                    RuntimeError::SessionUnavailable { .. } => {
                        DomainError::not_found("session_not_found", "会话不存在或无法查询")
                    }
                    RuntimeError::RpcRejected { message, .. } => {
                        let msg = if message.trim().is_empty() {
                            "Codex 拒绝修改会话名称".to_string()
                        } else {
                            message
                        };
                        DomainError::conflict("session_rename_rejected", msg)
                    }
                    _ => DomainError::unavailable(
                        "codex_unavailable",
                        "无法连接 Codex 共享 daemon，请稍后重试",
                    ),
                })?;
            let status = match info.status {
                SessionStatus::Active => "active",
                SessionStatus::Idle => "idle",
                SessionStatus::Offline => "offline",
                SessionStatus::Unavailable => "unavailable",
                SessionStatus::Error => "error",
            };
            Ok(json!({
                "id": info.id,
                "provider": info.provider,
                "runtime": "codex",
                "name": info.name,
                "status": status,
                "archived": info.archived,
                "model": info.model,
                "reasoningEffort": info.reasoning_effort,
                "cwd": info.cwd,
                "usable": info.is_usable(),
                "canRename": true,
            }))
        })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let session = self
                .manager
                .update_session_model(session_id, model, reasoning_effort)
                .await
                .map_err(map_runtime_error)?;
            Ok(serde_json::to_value(session).unwrap_or_else(|_| json!({})))
        })
    }

    fn list_member_mcp<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let servers = self
                .manager
                .list_mcp_servers(session_id)
                .await
                .map_err(|_| {
                    DomainError::unavailable(
                        "capability_metadata_unavailable",
                        "无法读取能力目录，请刷新后重试",
                    )
                })?;
            Ok(json!({ "servers": servers }))
        })
    }

    fn list_member_mcp_for_runtime<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd);
            let servers = self
                .manager
                .list_mcp_servers_for_runtime(kind, session_id, cwd_opt)
                .await
                .map_err(|_| {
                    DomainError::unavailable(
                        "capability_metadata_unavailable",
                        "无法读取能力目录，请刷新后重试",
                    )
                })?;
            Ok(json!({ "servers": servers }))
        })
    }

    fn list_channel_skills<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let skills = self.manager.list_channel_skills(cwd);
            Ok(json!({ "skills": skills, "errors": [] }))
        })
    }

    fn list_channel_skills_for_runtimes<'a>(
        &'a self,
        cwd: &'a str,
        runtimes: &'a [String],
        force_reload: bool,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async move {
            let mut kinds = Vec::with_capacity(runtimes.len());
            for rt in runtimes {
                kinds.push(parse_runtime(rt)?);
            }
            let skills = self
                .manager
                .list_channel_skills_for_runtimes_async(cwd, &kinds, force_reload)
                .await;
            Ok(json!({ "skills": skills, "errors": [] }))
        })
    }

    fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            self.manager.apply_codex_proxy().await.map_err(|_| {
                DomainError::unavailable("codex_daemon_unavailable", "Service Unavailable")
            })
        })
    }

    fn terminal_hub(&self) -> Option<TerminalHub> {
        Some(self.manager.terminal_hub().clone())
    }

    fn prepare_terminal<'a>(
        &'a self,
        runtime: &'a str,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async move {
            let kind = parse_runtime(runtime)?;
            self.manager
                .prepare_terminal(kind, session_id)
                .await
                .map_err(|err| DomainError::unavailable("terminal_unavailable", err.to_string()))
        })
    }

    fn agent_setup(&self) -> Option<Arc<AgentSetupService>> {
        Some(Arc::clone(&self.agent_setup))
    }

    fn invalidate_agent_setup_cache(&self) {
        self.manager.invalidate_setup_cache();
    }

    fn wake_dispatcher(&self) {
        if let Ok(guard) = self.dispatcher_wake.lock() {
            if let Some(ref wake) = *guard {
                wake();
            }
        }
    }
}
