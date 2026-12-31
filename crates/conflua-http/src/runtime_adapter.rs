use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::markdown::{inline_images, rewrite_managed_images};
use conflua_domain::models::{
    CapabilityReference, Delivery, DeliveryMode, DeliveryStatus, HostingMode, Presence,
    SubmissionMethod,
};
use conflua_runtimes::agent_setup::AgentSetupService;
use conflua_runtimes::codex::CodexQueueHead;
use conflua_runtimes::dispatch::{
    ActivationWork, ClaimedDelivery, DeliveryCoordinator, DeliveryOutcome, DeliveryOutcomeKind,
    DeliveryRunner, DeliveryRunnerConfig, DispatchLock, FileDispatchLock, PostgresDispatchLease,
    PostgresLeaseStore, PresenceRefresher, PresenceRunner,
};
use conflua_runtimes::manager::{RuntimeManager, RuntimeManagerConfig};
use conflua_runtimes::terminal::TerminalHub;
use conflua_runtimes::traits::{
    CapabilityRef, DeliveryImage, DeliveryRequest, RuntimeError, RuntimeKind,
    SessionActivityCallback, SessionStatus,
};
use conflua_storage::files::DEFAULT_MAX_IMAGE_BYTES;
use conflua_storage::repo::member_ops::ActiveBoundSessionRow;
use conflua_storage::{
    DbPool, LocalImageStore, PreferencesStore, QueuedActivationCandidate, Storage, QUEUED_NOTE,
};
use futures_util::stream::{self, StreamExt};
use regex::Regex;
use serde_json::{json, Value};

use crate::ports::{BoxFuture, RuntimeAdapterPort};
use crate::state::ExternalSessionTracker;

const UNCERTAIN_SUBMISSION_ERROR: &str = "提交结果未知，请先核查会话再决定是否重发";
const DEFAULT_DEFERRED_REASON: &str = "投递暂时不可用，稍后重试";
const EXTERNAL_SESSION_COLLISION_NOTE: &str =
    "检测到该会话近期在外部终端活跃，已延迟自动拉起以避免进程冲突；建议切换为外部会话（external）模式";
const DEFER_RETRY_MAX_SECONDS: i64 = 30;

fn adapter_external_trackers() -> &'static Mutex<HashMap<usize, ExternalSessionTracker>> {
    static REGISTRY: OnceLock<Mutex<HashMap<usize, ExternalSessionTracker>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register_adapter_external_sessions(ptr: usize, tracker: ExternalSessionTracker) {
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
const ACTIVATION_CHECK_COOLDOWN: Duration = Duration::from_secs(2);
const ACTIVATION_CHECK_PRUNE_AFTER: Duration = Duration::from_secs(60);
const ACTIVATION_REQUESTED_NOTE: &str = "已请求启动原队列首项，等待接收确认";
const ACTIVATION_REJECTED_NOTE: &str = "已入队；启动请求未被接受，继续核验原会话输入";
const ACTIVATION_UNKNOWN_NOTE: &str = "已入队；无法确认队列启动结果，不重复启动或提交";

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
    dispatcher_wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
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

/// Thin storage adapter bridging `conflua_storage::Storage` to `PostgresLeaseStore`.
struct StoragePostgresLeaseStore {
    storage: Storage,
}

impl PostgresLeaseStore for StoragePostgresLeaseStore {
    fn acquire_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
        ttl_secs: f64,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            self.storage
                .acquire_dispatch_lease(scope, owner_id, ttl_secs)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn renew_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
        ttl_secs: f64,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            self.storage
                .renew_dispatch_lease(scope, owner_id, ttl_secs)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn release_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.storage
                .release_dispatch_lease(scope, owner_id)
                .await
                .map_err(|e| e.to_string())
        })
    }
}

fn markdown_image_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]\(([^)\r\n]+)\)").expect("valid md image regex")
    })
}

fn uri_scheme_or_drive_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:").expect("valid scheme regex"))
}

fn to_clean_posix_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(windows)]
    {
        let stripped = if let Some(rest) = raw.strip_prefix(r"\\?\") {
            if rest
                .as_bytes()
                .get(..4)
                .is_some_and(|p| p.eq_ignore_ascii_case(br"UNC\"))
            {
                format!(r"\\{}", &rest[4..])
            } else {
                rest.to_string()
            }
        } else {
            raw.into_owned()
        };
        stripped.replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        raw.into_owned()
    }
}

fn extract_relative_image_destination(raw_inner: &str) -> Option<String> {
    let inner = raw_inner.trim();
    if inner.is_empty() {
        return None;
    }
    let dest = if let Some(rest) = inner.strip_prefix('<') {
        let close = rest.find('>')?;
        rest[..close].trim()
    } else {
        inner.split_whitespace().next()?
    };
    if dest.is_empty()
        || dest.starts_with('/')
        || dest.starts_with('\\')
        || uri_scheme_or_drive_regex().is_match(dest)
    {
        return None;
    }
    let cleaned = dest
        .split('#')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("");
    if cleaned.is_empty() {
        return None;
    }
    let decoded = percent_decode_utf8(cleaned);
    if decoded.is_empty()
        || decoded.starts_with('/')
        || decoded.starts_with('\\')
        || uri_scheme_or_drive_regex().is_match(&decoded)
    {
        return None;
    }
    Some(decoded)
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

/// Project managed `/api/channel/{cid}/image/{id}` URLs to clean local file paths and collect
/// deduplicated multimodal image attachments (managed uploads + sandboxed workspace raster images),
/// matching Python `ImageMessageText.text()` + `ImageMessageText.delivery_images()`.
fn project_delivery_content_and_images(
    images_root: Option<&Path>,
    room_id: &str,
    channel_id: &str,
    content: &str,
    workspace_path: &str,
) -> (String, Vec<DeliveryImage>) {
    let mut local_paths: BTreeMap<String, String> = BTreeMap::new();
    let mut resolved: Vec<DeliveryImage> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    if let Some(root) = images_root {
        if let Ok(store) =
            LocalImageStore::new(root, Some(channel_id.to_string()), DEFAULT_MAX_IMAGE_BYTES)
        {
            for reference in inline_images(content, channel_id) {
                if !seen_ids.insert(reference.id.clone()) {
                    continue;
                }
                if let Ok(image) = store.read(room_id, &reference.id) {
                    let posix = to_clean_posix_path(Path::new(&image.path));
                    let dedup_key = if cfg!(windows) {
                        posix.to_ascii_lowercase()
                    } else {
                        posix.clone()
                    };
                    local_paths.insert(reference.id, posix.clone());
                    if seen_paths.insert(dedup_key) {
                        resolved.push(DeliveryImage {
                            path: posix,
                            media_type: image.media_type,
                        });
                    }
                }
            }
        }
    }

    let ws_trimmed = workspace_path.trim();
    if !ws_trimmed.is_empty() {
        let spans = conflua_domain::markdown::code_spans(content);
        for caps in markdown_image_regex().captures_iter(content) {
            let Some(full) = caps.get(0) else {
                continue;
            };
            if spans
                .iter()
                .any(|&(s, e)| full.start() >= s && full.start() < e)
            {
                continue;
            }
            let Some(dest_match) = caps.get(1) else {
                continue;
            };
            let Some(relative) = extract_relative_image_destination(dest_match.as_str()) else {
                continue;
            };
            if conflua_workspace::path_policy::delivery_raster_image_media_type(&relative).is_none()
            {
                continue;
            }
            let Ok((_, target, _)) = conflua_workspace::path_policy::resolve_sandboxed_path(
                ws_trimmed, &relative, false, false,
            ) else {
                continue;
            };
            let Some(media_type) = target
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(conflua_workspace::path_policy::delivery_raster_image_media_type)
            else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(&target) else {
                continue;
            };
            if !meta.is_file() || meta.len() > DEFAULT_MAX_IMAGE_BYTES as u64 {
                continue;
            }
            let posix = to_clean_posix_path(&target);
            let dedup_key = if cfg!(windows) {
                posix.to_ascii_lowercase()
            } else {
                posix.clone()
            };
            if seen_paths.insert(dedup_key) {
                resolved.push(DeliveryImage {
                    path: posix,
                    media_type: media_type.to_string(),
                });
            }
        }
    }

    let projected = if local_paths.is_empty() {
        content.to_string()
    } else {
        rewrite_managed_images(content, channel_id, &local_paths)
    };
    (projected, resolved)
}

/// Persisted-storage-backed `DeliveryCoordinator` driving background agent deliveries.
pub struct StorageDeliveryCoordinator {
    storage: Storage,
    manager: Arc<RuntimeManager>,
    external_sessions: ExternalSessionTracker,
    images_root: Option<PathBuf>,
    delivery_contexts: Mutex<HashMap<String, (String, String, String, Delivery)>>,
    retry_counts: Mutex<HashMap<String, u32>>,
    request_presence: Mutex<Option<SessionActivityCallback>>,
    activation_contexts: Mutex<HashMap<String, QueuedActivationCandidate>>,
    activation_checked_at: Mutex<HashMap<String, Instant>>,
    queue_cursors: Mutex<HashMap<String, String>>,
    history_cursors: Mutex<HashMap<String, String>>,
    unavailable_queue_sessions: Mutex<HashSet<String>>,
    unavailable_history_sessions: Mutex<HashSet<String>>,
}

impl StorageDeliveryCoordinator {
    pub fn new(storage: Storage, manager: Arc<RuntimeManager>) -> Self {
        Self {
            storage,
            manager,
            external_sessions: ExternalSessionTracker::default(),
            images_root: None,
            delivery_contexts: Mutex::new(HashMap::new()),
            retry_counts: Mutex::new(HashMap::new()),
            request_presence: Mutex::new(None),
            activation_contexts: Mutex::new(HashMap::new()),
            activation_checked_at: Mutex::new(HashMap::new()),
            queue_cursors: Mutex::new(HashMap::new()),
            history_cursors: Mutex::new(HashMap::new()),
            unavailable_queue_sessions: Mutex::new(HashSet::new()),
            unavailable_history_sessions: Mutex::new(HashSet::new()),
        }
    }

    pub fn with_images_root(mut self, images_root: PathBuf) -> Self {
        self.images_root = Some(images_root);
        self
    }

    pub fn with_external_sessions(mut self, tracker: ExternalSessionTracker) -> Self {
        self.external_sessions = tracker;
        self
    }

    pub fn external_sessions(&self) -> &ExternalSessionTracker {
        &self.external_sessions
    }

    fn is_external_collision(&self, session_id: &str) -> bool {
        let managed_live = self
            .manager
            .active_managed_session_ids()
            .into_iter()
            .any(|active| active.eq_ignore_ascii_case(session_id));
        !managed_live && self.external_sessions.is_recently_active(session_id)
    }

    pub fn set_request_presence(&self, callback: SessionActivityCallback) {
        if let Ok(mut guard) = self.request_presence.lock() {
            *guard = Some(callback);
        }
    }

    fn next_defer_backoff_seconds(&self, delivery_id: &str) -> i64 {
        let attempt = self
            .retry_counts
            .lock()
            .map(|mut map| {
                let entry = map.entry(delivery_id.to_string()).or_insert(0);
                let current = *entry;
                *entry = current.saturating_add(1);
                current
            })
            .unwrap_or(0);
        (1_i64 << attempt.min(5)).min(DEFER_RETRY_MAX_SECONDS)
    }

    fn clear_retry_count(&self, delivery_id: &str) {
        if let Ok(mut map) = self.retry_counts.lock() {
            map.remove(delivery_id);
        }
    }

    fn notify_presence_refresh(&self, session_id: &str) {
        let cb = self.request_presence.lock().ok().and_then(|g| g.clone());
        if let Some(callback) = cb {
            callback(session_id);
        }
    }

    async fn claim_activation_if_dispatchable(
        &self,
        session_id: &str,
        head: &CodexQueueHead,
        channel_hint: Option<(&str, &str)>,
    ) -> bool {
        let now = Utc::now();
        if let Some((room_id, channel_id)) = channel_hint {
            match self
                .storage
                .claim_activation_atomic(
                    room_id,
                    channel_id,
                    session_id,
                    &head.id,
                    head.client_message_id.as_deref(),
                    now,
                )
                .await
            {
                Ok(true) => return true,
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(
                        session_id = %session_id,
                        queued_submission_id = %head.id,
                        error = %err,
                        "unable to claim Codex queue activation on channel hint"
                    );
                    return false;
                }
            }
        }

        // Fallback lookup across active channels in case the FIFO head belongs to another channel.
        let candidates = match self
            .storage
            .list_queued_activation_candidates(&HashSet::new(), now)
            .await
        {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    error = %err,
                    "unable to list queued activation candidates"
                );
                return false;
            }
        };
        let matched = candidates.into_iter().find(|cand| {
            cand.target_session_id == session_id
                && cand.queued_submission_id == head.id
                && head
                    .client_message_id
                    .as_deref()
                    .is_none_or(|cid| cand.client_message_id == cid)
        });
        let Some(cand) = matched else {
            return false;
        };
        if channel_hint == Some((cand.room_id.as_str(), cand.channel_id.as_str())) {
            return false;
        }
        match self
            .storage
            .claim_activation_atomic(
                &cand.room_id,
                &cand.channel_id,
                session_id,
                &head.id,
                head.client_message_id.as_deref(),
                now,
            )
            .await
        {
            Ok(claimed) => claimed,
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    queued_submission_id = %head.id,
                    error = %err,
                    "unable to claim Codex queue activation"
                );
                false
            }
        }
    }

    pub(crate) async fn activate_after_submission(
        &self,
        session_id: &str,
        client_message_id: &str,
        submission_note: Option<&str>,
        expected_head: Option<&CodexQueueHead>,
        channel_hint: Option<(&str, &str)>,
    ) {
        let trimmed_note = submission_note.map(str::trim).filter(|s| !s.is_empty());
        let prefix = trimmed_note.map(|s| format!("{s}；")).unwrap_or_default();
        let fallback_note = trimmed_note.unwrap_or(QUEUED_NOTE);

        let head = match self.manager.codex_activation_candidate(session_id).await {
            Ok(Some(head)) => head,
            Ok(None) => {
                let _ = self
                    .storage
                    .set_delivery_note_atomic(
                        session_id,
                        client_message_id,
                        fallback_note,
                        Utc::now(),
                    )
                    .await;
                return;
            }
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    client_message_id = %client_message_id,
                    error = %err,
                    "unable to inspect Codex queue activation candidate"
                );
                let note = format!("{prefix}{ACTIVATION_UNKNOWN_NOTE}");
                let _ = self
                    .storage
                    .set_delivery_note_atomic(session_id, client_message_id, &note, Utc::now())
                    .await;
                return;
            }
        };

        if let Some(expected) = expected_head {
            if head != *expected {
                let _ = self
                    .storage
                    .set_delivery_note_atomic(
                        session_id,
                        client_message_id,
                        fallback_note,
                        Utc::now(),
                    )
                    .await;
                return;
            }
        }

        if self.is_external_collision(session_id) {
            tracing::warn!(
                session_id = %session_id,
                queued_submission_id = %head.id,
                "external_session_collision_prevented"
            );
            return;
        }

        if !self
            .claim_activation_if_dispatchable(session_id, &head, channel_hint)
            .await
        {
            let _ = self
                .storage
                .set_delivery_note_atomic(session_id, client_message_id, fallback_note, Utc::now())
                .await;
            return;
        }

        let note_client_id = head
            .client_message_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(client_message_id);

        match self
            .manager
            .codex_activate_queued_submission(session_id, &head.id)
            .await
        {
            Ok(_turn_id) => {
                let note = format!("{prefix}{ACTIVATION_REQUESTED_NOTE}");
                let _ = self
                    .storage
                    .set_delivery_note_atomic(session_id, note_client_id, &note, Utc::now())
                    .await;
                self.notify_presence_refresh(session_id);
            }
            Err(RuntimeError::RpcRejected { message, .. }) => {
                tracing::info!(
                    session_id = %session_id,
                    queued_submission_id = %head.id,
                    error = %message,
                    "Codex queue activation rejected"
                );
                let note = format!("{prefix}{ACTIVATION_REJECTED_NOTE}");
                let _ = self
                    .storage
                    .set_delivery_note_atomic(session_id, client_message_id, &note, Utc::now())
                    .await;
            }
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    queued_submission_id = %head.id,
                    error = %err,
                    "Codex queue activation outcome unknown"
                );
                let note = format!("{prefix}{ACTIVATION_UNKNOWN_NOTE}");
                let _ = self
                    .storage
                    .set_delivery_note_atomic(session_id, client_message_id, &note, Utc::now())
                    .await;
            }
        }
    }

    async fn observe_queue(&self, session_id: &str, target_ids: &HashSet<String>) {
        let latest = match self.manager.codex_read_queue_page(session_id, None).await {
            Ok(page) => page,
            Err(err) => {
                let first_time = self
                    .unavailable_queue_sessions
                    .lock()
                    .map(|mut set| set.insert(session_id.to_string()))
                    .unwrap_or(false);
                if first_time {
                    tracing::warn!(
                        session_id = %session_id,
                        error = %err,
                        "queue receipt observation unavailable"
                    );
                }
                return;
            }
        };

        let mut inputs = latest.inputs;
        let saved_cursor = self
            .queue_cursors
            .lock()
            .ok()
            .and_then(|map| map.get(session_id).cloned());
        let next_cursor = if let Some(cursor) = saved_cursor {
            match self
                .manager
                .codex_read_queue_page(session_id, Some(&cursor))
                .await
            {
                Ok(older) => {
                    inputs.extend(older.inputs);
                    older.next_cursor
                }
                Err(err) => {
                    tracing::debug!(
                        session_id = %session_id,
                        error = %err,
                        "resetting stale Codex queue cursor"
                    );
                    latest.next_cursor
                }
            }
        } else {
            latest.next_cursor
        };

        if let Ok(mut cursors) = self.queue_cursors.lock() {
            if let Some(next) = next_cursor {
                cursors.insert(session_id.to_string(), next);
            } else {
                cursors.remove(session_id);
            }
        }
        if let Ok(mut unavail) = self.unavailable_queue_sessions.lock() {
            unavail.remove(session_id);
        }

        let now = Utc::now();
        for queued in inputs {
            if !target_ids.contains(&queued.client_message_id) {
                continue;
            }
            if let Err(err) = self
                .storage
                .confirm_delivery_queued_atomic(
                    session_id,
                    &queued.client_message_id,
                    &queued.submission_id,
                    &queued.receipt,
                    now,
                )
                .await
            {
                tracing::warn!(
                    session_id = %session_id,
                    client_message_id = %queued.client_message_id,
                    error = %err,
                    "unable to confirm queued Codex delivery"
                );
            }
        }
    }
}

impl DeliveryCoordinator for StorageDeliveryCoordinator {
    fn recover<'a>(&'a self) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let interrupted = self
                .storage
                .interrupt_submitting_deliveries(Utc::now())
                .await
                .map_err(|e| e.to_string())?;
            if !interrupted.is_empty() {
                tracing::info!(
                    count = interrupted.len(),
                    "recovered interrupted submitting deliveries as unknown"
                );
            }
            Ok(())
        })
    }

    fn claim_activation<'a>(
        &'a self,
        excluded_sessions: &'a HashSet<String>,
    ) -> BoxFuture<'a, Result<Option<ActivationWork>, String>> {
        Box::pin(async move {
            let candidates = self
                .storage
                .list_queued_activation_candidates(excluded_sessions, Utc::now())
                .await
                .map_err(|e| e.to_string())?;
            if candidates.is_empty() {
                return Ok(None);
            }

            let now_inst = Instant::now();
            let chosen = {
                let mut checked = self
                    .activation_checked_at
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                checked.retain(|_, ts| now_inst.duration_since(*ts) < ACTIVATION_CHECK_PRUNE_AFTER);
                let mut found = None;
                for cand in candidates {
                    if checked
                        .get(&cand.delivery_id)
                        .is_some_and(|ts| now_inst.duration_since(*ts) < ACTIVATION_CHECK_COOLDOWN)
                    {
                        continue;
                    }
                    checked.insert(cand.delivery_id.clone(), now_inst);
                    found = Some(cand);
                    break;
                }
                found
            };

            let Some(cand) = chosen else {
                return Ok(None);
            };
            let work = ActivationWork {
                session_id: cand.target_session_id.clone(),
                delivery_id: cand.delivery_id.clone(),
            };
            if let Ok(mut map) = self.activation_contexts.lock() {
                map.insert(cand.delivery_id.clone(), cand);
            }
            Ok(Some(work))
        })
    }

    fn check_activation<'a>(&'a self, work: ActivationWork) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let cand = self
                .activation_contexts
                .lock()
                .ok()
                .and_then(|mut map| map.remove(&work.delivery_id));
            let Some(cand) = cand else {
                return;
            };
            let expected = CodexQueueHead {
                id: cand.queued_submission_id.clone(),
                client_message_id: Some(cand.client_message_id.clone()),
            };
            self.activate_after_submission(
                &cand.target_session_id,
                &cand.client_message_id,
                None,
                Some(&expected),
                Some((&cand.room_id, &cand.channel_id)),
            )
            .await;
        })
    }

    fn claim_delivery<'a>(
        &'a self,
        excluded_sessions: &'a HashSet<String>,
    ) -> BoxFuture<'a, Result<Option<ClaimedDelivery>, String>> {
        Box::pin(async move {
            let channels = self
                .storage
                .list_pending_delivery_channels(excluded_sessions)
                .await
                .map_err(|e| e.to_string())?;
            if channels.is_empty() {
                return Ok(None);
            }

            let now = Utc::now();
            for (room_id, channel_id) in channels {
                let Some(claimed) = self
                    .storage
                    .claim_next_pending_delivery_in_channel(
                        &room_id,
                        &channel_id,
                        excluded_sessions,
                        now,
                    )
                    .await
                    .map_err(|e| e.to_string())?
                else {
                    continue;
                };

                if claimed.delivery.delivery_mode == DeliveryMode::Pull
                    || claimed.target_member_hosting_mode == HostingMode::External
                {
                    continue;
                }

                if let Some(ref rt) = claimed.session_runtime {
                    if let Some(kind) = RuntimeKind::parse(rt) {
                        self.manager
                            .remember_session_runtime(&claimed.delivery.target_session_id, kind);
                    }
                }

                let delivery_id = claimed.delivery.id.clone();
                let target_session_id = claimed.delivery.target_session_id.clone();
                let client_message_id = claimed.delivery.client_message_id.clone();
                let sender = format!("{}（{}）", claimed.sender_name, claimed.sender_id);
                let recipient = if claimed.recipient_name.is_empty() {
                    claimed.recipient_id.clone()
                } else {
                    format!("{}（{}）", claimed.recipient_name, claimed.recipient_id)
                };
                let capabilities = claimed
                    .capabilities
                    .into_iter()
                    .map(|cap| match cap {
                        CapabilityReference::Skill { id, name } => CapabilityRef {
                            kind: "skill".to_string(),
                            id,
                            name,
                        },
                        CapabilityReference::McpServer { id, name } => CapabilityRef {
                            kind: "mcp_server".to_string(),
                            id,
                            name,
                        },
                    })
                    .collect();

                let (projected_content, delivery_images) = project_delivery_content_and_images(
                    self.images_root.as_deref(),
                    &claimed.room_id,
                    &claimed.channel_id,
                    &claimed.message_content,
                    &claimed.workspace_path,
                );

                if let Ok(mut map) = self.delivery_contexts.lock() {
                    map.insert(
                        delivery_id.clone(),
                        (
                            claimed.room_id,
                            claimed.channel_id.clone(),
                            claimed.message_id,
                            claimed.delivery,
                        ),
                    );
                }

                let preferred_reasoning_effort = match self
                    .storage
                    .find_session_model_and_effort_globally(&target_session_id)
                    .await
                {
                    Ok(Some((_rt, _model, effort))) => effort,
                    Ok(None) => None,
                    Err(err) => {
                        tracing::warn!(
                            session_id = %target_session_id,
                            error = %err,
                            "failed to load session effort for delivery resume"
                        );
                        None
                    }
                };

                return Ok(Some(ClaimedDelivery {
                    request: DeliveryRequest {
                        delivery_id,
                        channel_id: claimed.channel_id,
                        message_seq: claimed.message_seq,
                        sender,
                        recipient,
                        target_session_id,
                        client_message_id,
                        workspace_path: claimed.workspace_path,
                        content: projected_content,
                        refer_message_seq: claimed.reply_to_message_seq,
                        capabilities,
                        images: delivery_images,
                        steer_if_active: true,
                        preferred_reasoning_effort,
                    },
                }));
            }
            Ok(None)
        })
    }

    fn submit<'a>(&'a self, work: ClaimedDelivery) -> BoxFuture<'a, Option<DeliveryOutcome>> {
        Box::pin(async move {
            let delivery_id = work.request.delivery_id.clone();
            let sid = work.request.target_session_id.clone();
            if self.is_external_collision(&sid) {
                tracing::warn!(
                    delivery_id = %delivery_id,
                    session_id = %sid,
                    "external_session_collision_prevented"
                );
                return Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Deferred,
                    receipt: None,
                    error: Some(EXTERNAL_SESSION_COLLISION_NOTE.to_string()),
                });
            }
            match self.manager.deliver(&work.request).await {
                Ok(receipt) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Submitted,
                    receipt: Some(receipt),
                    error: None,
                }),
                Err(RuntimeError::DeliveryDeferred { message, .. }) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Deferred,
                    receipt: None,
                    error: Some(message),
                }),
                Err(RuntimeError::SubmissionUnknown { message, .. }) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Unknown,
                    receipt: None,
                    error: Some(if message.trim().is_empty() {
                        UNCERTAIN_SUBMISSION_ERROR.to_string()
                    } else {
                        message
                    }),
                }),
                Err(RuntimeError::Timeout { .. }) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Unknown,
                    receipt: None,
                    error: Some(UNCERTAIN_SUBMISSION_ERROR.to_string()),
                }),
                Err(err) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Rejected,
                    receipt: None,
                    error: Some(err.to_string()),
                }),
            }
        })
    }

    fn complete<'a>(&'a self, outcome: DeliveryOutcome) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let ctx = self
                .delivery_contexts
                .lock()
                .ok()
                .and_then(|mut m| m.remove(&outcome.delivery_id));
            let Some((room_id, channel_id, msg_id, mut delivery)) = ctx else {
                return;
            };
            let now = Utc::now();
            delivery.updated_at = now;

            match outcome.kind {
                DeliveryOutcomeKind::Deferred => {
                    let delay_secs = self.next_defer_backoff_seconds(&delivery.id);
                    let reason = outcome
                        .error
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(DEFAULT_DEFERRED_REASON);
                    let next_attempt_at = now + chrono::Duration::seconds(delay_secs);
                    if let Err(err) = self
                        .storage
                        .defer_delivery_atomic(
                            &room_id,
                            &channel_id,
                            &msg_id,
                            &delivery.id,
                            reason,
                            next_attempt_at,
                            now,
                        )
                        .await
                    {
                        tracing::warn!(
                            delivery_id = %delivery.id,
                            error = %err,
                            "unable to persist deferred delivery"
                        );
                    }
                    return;
                }
                DeliveryOutcomeKind::Unknown => {
                    self.clear_retry_count(&delivery.id);
                    delivery.status = DeliveryStatus::Unknown;
                    delivery.error = Some(
                        outcome
                            .error
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| UNCERTAIN_SUBMISSION_ERROR.to_string()),
                    );
                }
                DeliveryOutcomeKind::Rejected => {
                    self.clear_retry_count(&delivery.id);
                    delivery.status = DeliveryStatus::Rejected;
                    delivery.error = outcome.error;
                }
                DeliveryOutcomeKind::Submitted => {
                    self.clear_retry_count(&delivery.id);
                    if let Some(receipt) = outcome.receipt {
                        match receipt.method {
                            conflua_runtimes::traits::SubmissionMethod::Queue => {
                                delivery.status = DeliveryStatus::Queued;
                                delivery.queued_at = Some(now);
                                delivery.queued_submission_id = Some(receipt.submission_id);
                                delivery.submission_method = Some(SubmissionMethod::Queue);
                                delivery.receipt = (!receipt.raw.is_null()).then_some(receipt.raw);
                            }
                            conflua_runtimes::traits::SubmissionMethod::Steer => {
                                delivery.status = DeliveryStatus::Queued;
                                delivery.submission_method = Some(SubmissionMethod::Steer);
                                delivery.steered_turn_id =
                                    Some(if receipt.submission_id.trim().is_empty() {
                                        delivery.client_message_id.clone()
                                    } else {
                                        receipt.submission_id
                                    });
                                delivery.queued_at = None;
                                delivery.queued_submission_id = None;
                                delivery.receipt = None;
                                delivery.activation_attempted_at = None;
                            }
                            conflua_runtimes::traits::SubmissionMethod::Prompt => {
                                let turn_id = if receipt.submission_id.trim().is_empty() {
                                    delivery.client_message_id.clone()
                                } else {
                                    receipt.submission_id
                                };
                                delivery.status = DeliveryStatus::Received;
                                delivery.submission_method = Some(SubmissionMethod::Prompt);
                                delivery.received_at = Some(now);
                                delivery.received_item_id =
                                    Some(delivery.client_message_id.clone());
                                delivery.received_turn_id = Some(turn_id);
                                delivery.queued_at = None;
                                delivery.queued_submission_id = None;
                                delivery.receipt = None;
                                delivery.activation_attempted_at = None;
                                delivery.steered_turn_id = None;
                            }
                        }
                    } else {
                        delivery.status = DeliveryStatus::Rejected;
                        delivery.error = outcome.error;
                    }
                }
            }

            let is_prompt_received = delivery.status == DeliveryStatus::Received
                && delivery.submission_method == Some(SubmissionMethod::Prompt);
            let is_queued_queue = delivery.status == DeliveryStatus::Queued
                && delivery.submission_method == Some(SubmissionMethod::Queue);
            let target_session_id = delivery.target_session_id.clone();
            let client_message_id = delivery.client_message_id.clone();
            let submission_note = delivery.note.clone();

            match self
                .storage
                .complete_delivery_atomic(&room_id, &channel_id, &msg_id, &delivery)
                .await
            {
                Ok(()) => {
                    if is_queued_queue {
                        self.activate_after_submission(
                            &target_session_id,
                            &client_message_id,
                            submission_note.as_deref(),
                            None,
                            Some((&room_id, &channel_id)),
                        )
                        .await;
                    } else if is_prompt_received {
                        self.notify_presence_refresh(&target_session_id);
                    }
                }
                Err(err) => {
                    tracing::warn!(
                        delivery_id = %delivery.id,
                        error = %err,
                        "unable to persist completed delivery"
                    );
                }
            }
        })
    }

    fn unconfirmed_inputs<'a>(
        &'a self,
    ) -> BoxFuture<'a, Result<HashMap<String, Vec<String>>, String>> {
        Box::pin(async move {
            self.storage
                .list_unconfirmed_codex_inputs()
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn observe<'a>(&'a self, session_id: String, client_ids: Vec<String>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if client_ids.is_empty() {
                return;
            }
            let target_ids: HashSet<String> = client_ids.into_iter().collect();
            self.observe_queue(&session_id, &target_ids).await;

            let latest = match self.manager.codex_read_input_page(&session_id, None).await {
                Ok(page) => page,
                Err(err) => {
                    let first_time = self
                        .unavailable_history_sessions
                        .lock()
                        .map(|mut set| set.insert(session_id.clone()))
                        .unwrap_or(false);
                    if first_time {
                        if matches!(
                            err,
                            RuntimeError::SessionUnavailable { .. }
                                | RuntimeError::RpcRejected { code: -32601, .. }
                        ) {
                            tracing::info!(
                                session_id = %session_id,
                                error = %err,
                                "input receipt observation unavailable"
                            );
                        } else {
                            tracing::warn!(
                                session_id = %session_id,
                                error = %err,
                                "input receipt observation unavailable"
                            );
                        }
                    }
                    return;
                }
            };

            let mut inputs = latest.inputs;
            let saved_cursor = self
                .history_cursors
                .lock()
                .ok()
                .and_then(|map| map.get(&session_id).cloned());
            let next_cursor = if let Some(cursor) = saved_cursor {
                match self
                    .manager
                    .codex_read_input_page(&session_id, Some(&cursor))
                    .await
                {
                    Ok(older) => {
                        inputs.extend(older.inputs);
                        older.next_cursor
                    }
                    Err(err) => {
                        tracing::debug!(
                            session_id = %session_id,
                            error = %err,
                            "resetting stale Codex input history cursor"
                        );
                        latest.next_cursor
                    }
                }
            } else {
                latest.next_cursor
            };

            if let Ok(mut cursors) = self.history_cursors.lock() {
                if let Some(next) = next_cursor {
                    cursors.insert(session_id.clone(), next);
                } else {
                    cursors.remove(&session_id);
                }
            }
            if let Ok(mut unavail) = self.unavailable_history_sessions.lock() {
                unavail.remove(&session_id);
            }

            let now = Utc::now();
            let mut confirmed = false;
            for received in inputs {
                if !target_ids.contains(&received.client_message_id) {
                    continue;
                }
                match self
                    .storage
                    .confirm_delivery_received_atomic(
                        &session_id,
                        &received.client_message_id,
                        &received.item_id,
                        &received.turn_id,
                        now,
                    )
                    .await
                {
                    Ok(true) => confirmed = true,
                    Ok(false) => {}
                    Err(err) => {
                        tracing::warn!(
                            session_id = %session_id,
                            client_message_id = %received.client_message_id,
                            error = %err,
                            "unable to confirm received Codex delivery"
                        );
                    }
                }
            }

            if confirmed {
                self.notify_presence_refresh(&session_id);
            }
        })
    }
}

const PRESENCE_REFRESH_CONCURRENCY: usize = 8;
const PRESENCE_INSPECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Persisted-storage-backed `PresenceRefresher` inspecting live runtime status and persisting
/// changes atomically (only when `presence` or `activity` actually changed).
pub struct StoragePresenceRefresher {
    storage: Storage,
    manager: Arc<RuntimeManager>,
}

impl StoragePresenceRefresher {
    pub fn new(storage: Storage, manager: Arc<RuntimeManager>) -> Self {
        Self { storage, manager }
    }

    async fn refresh_rows(&self, rows: Vec<ActiveBoundSessionRow>) {
        let rows: Vec<ActiveBoundSessionRow> = rows
            .into_iter()
            .filter(|row| row.hosting_mode != HostingMode::External)
            .collect();
        if rows.is_empty() {
            return;
        }
        let mut grouped: HashMap<String, Vec<ActiveBoundSessionRow>> = HashMap::new();
        for row in rows {
            let key = row.session_id.to_ascii_lowercase();
            grouped.entry(key).or_default().push(row);
        }

        let manager = Arc::clone(&self.manager);
        let storage = self.storage.clone();
        stream::iter(grouped.into_values())
            .map(move |group| {
                let manager = Arc::clone(&manager);
                let storage = storage.clone();
                async move {
                    let Some(first) = group.first() else {
                        return;
                    };
                    let kind = RuntimeKind::parse(&first.runtime).unwrap_or(RuntimeKind::Codex);
                    let sid = first.session_id.clone();
                    let (status, activity) = match tokio::time::timeout(
                        PRESENCE_INSPECT_TIMEOUT,
                        manager.inspect_session_presence(kind, &sid),
                    )
                    .await
                    {
                        Ok(result) => result,
                        Err(_) => {
                            tracing::warn!(
                                runtime = kind.as_str(),
                                session_id = %sid,
                                timeout_secs = PRESENCE_INSPECT_TIMEOUT.as_secs(),
                                "timed out inspecting session presence"
                            );
                            return;
                        }
                    };
                    let next_presence = match status {
                        SessionStatus::Active => Presence::Busy,
                        SessionStatus::Idle => Presence::Available,
                        SessionStatus::Offline
                        | SessionStatus::Unavailable
                        | SessionStatus::Error => Presence::Offline,
                    };
                    let changed = group.iter().any(|row| {
                        row.current_presence != next_presence || row.current_activity != activity
                    });
                    if !changed {
                        return;
                    }
                    if let Err(err) = storage
                        .update_member_and_session_presence_atomic(
                            &first.room_id,
                            &first.channel_id,
                            &first.member_id,
                            &sid,
                            next_presence,
                            &activity,
                            kind.as_str(),
                            None,
                            None,
                            None,
                            Utc::now(),
                        )
                        .await
                    {
                        tracing::warn!(
                            session_id = %sid,
                            error = %err,
                            "unable to persist refreshed session presence"
                        );
                    }
                }
            })
            .buffer_unordered(PRESENCE_REFRESH_CONCURRENCY)
            .collect::<Vec<()>>()
            .await;
    }
}

impl PresenceRefresher for StoragePresenceRefresher {
    fn refresh_all<'a>(&'a self, _full: bool) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            match self.storage.list_active_bound_sessions().await {
                Ok(rows) => self.refresh_rows(rows).await,
                Err(err) => {
                    tracing::warn!(error = %err, "unable to list active bound sessions for presence refresh");
                }
            }
        })
    }

    fn refresh_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, ()> {
        let target = session_id.to_string();
        Box::pin(async move {
            match self.storage.list_active_bound_sessions().await {
                Ok(rows) => {
                    let filtered: Vec<ActiveBoundSessionRow> = rows
                        .into_iter()
                        .filter(|r| r.session_id.eq_ignore_ascii_case(&target))
                        .collect();
                    self.refresh_rows(filtered).await;
                }
                Err(err) => {
                    tracing::warn!(
                        session_id = %target,
                        error = %err,
                        "unable to list active bound sessions for targeted presence refresh"
                    );
                }
            }
        })
    }
}

/// Owned handle keeping background runtime dispatcher & presence runners alive until shutdown.
pub struct RuntimeBackgroundHandle {
    manager: Arc<RuntimeManager>,
    delivery_runner: Option<DeliveryRunner>,
    presence_runner: Arc<Mutex<Option<PresenceRunner>>>,
}

impl RuntimeBackgroundHandle {
    /// Gracefully stop background runners and reap all hosted runtime child processes.
    pub async fn shutdown(mut self) {
        if let Some(runner) = self.delivery_runner.take() {
            runner.close().await;
        }
        let taken_presence = self
            .presence_runner
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(presence) = taken_presence {
            presence.close().await;
        }
        self.manager.shutdown().await;
    }
}

/// Build and start the live `RuntimeManager`, `LiveRuntimeAdapter`, `DeliveryRunner`, and
/// `PresenceRunner` (defaulting PostgreSQL lease schema to `"public"`).
pub fn start_live_runtimes(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    start_live_runtimes_with_schema(conflua_url, user_root, storage, preferences, None)
}

/// Build and start the live `RuntimeManager`, `LiveRuntimeAdapter`, `DeliveryRunner`, and
/// `PresenceRunner`, wiring `PostgresDispatchLease` (`ttl = 30s`, `lock_verify_interval = 10s`)
/// for PostgreSQL pools and `FileDispatchLock` (`lock_verify_interval = 30s`) for SQLite pools.
pub fn start_live_runtimes_with_schema(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
    pg_schema: Option<String>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    start_live_runtimes_with_schema_and_images_root(
        conflua_url,
        user_root,
        storage,
        preferences,
        pg_schema,
        None,
        None,
    )
}

/// Resolve the SQLite dispatch lock path from the actual configured SQLite database file path,
/// falling back to `<user_root>/data/conflua.db` for in-memory or default desktop databases.
pub fn resolve_sqlite_dispatch_lock_path(
    user_root: &std::path::Path,
    sqlite_db_path: Option<&std::path::Path>,
) -> PathBuf {
    sqlite_db_path
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| user_root.join("data").join("conflua.db"))
}

/// Same as [`start_live_runtimes_with_schema`], allowing explicit `images_root` and
/// `sqlite_db_path` overrides so attachment reads and SQLite dispatch locking align with the
/// active server configuration.
pub fn start_live_runtimes_with_schema_and_images_root(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
    pg_schema: Option<String>,
    images_root: Option<PathBuf>,
    sqlite_db_path: Option<PathBuf>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    start_live_runtimes_with_schema_images_and_exe(
        conflua_url,
        user_root,
        storage,
        preferences,
        pg_schema,
        images_root,
        sqlite_db_path,
        None,
    )
}

/// Same as [`start_live_runtimes_with_schema_and_images_root`], also allowing callers (such as
/// the embedded desktop runtime) to pass an explicit `current_exe` for MCP CLI resolution.
#[allow(clippy::too_many_arguments)]
pub fn start_live_runtimes_with_schema_images_and_exe(
    conflua_url: impl Into<String>,
    user_root: PathBuf,
    storage: Storage,
    preferences: Arc<PreferencesStore>,
    pg_schema: Option<String>,
    images_root: Option<PathBuf>,
    sqlite_db_path: Option<PathBuf>,
    current_exe: Option<&Path>,
) -> (Arc<LiveRuntimeAdapter>, RuntimeBackgroundHandle) {
    let prefs_fn = Arc::new(move || preferences.load().unwrap_or_default());
    let cfg = match current_exe {
        Some(exe) => RuntimeManagerConfig::new_with_exe(conflua_url, user_root.clone(), Some(exe)),
        None => RuntimeManagerConfig::new(conflua_url, user_root.clone()),
    };
    let manager = Arc::new(RuntimeManager::new(cfg, prefs_fn));
    let external_sessions = ExternalSessionTracker::default();
    let adapter = Arc::new(LiveRuntimeAdapter::new_with_external_sessions(
        Arc::clone(&manager),
        external_sessions.clone(),
    ));
    register_adapter_external_sessions(
        Arc::as_ptr(&adapter) as *const () as usize,
        external_sessions.clone(),
    );

    let (dispatch_lock, lock_verify_interval): (Arc<dyn DispatchLock>, Duration) =
        match storage.pool() {
            DbPool::Sqlite(_) => (
                Arc::new(FileDispatchLock::new(resolve_sqlite_dispatch_lock_path(
                    &user_root,
                    sqlite_db_path.as_deref(),
                ))),
                Duration::from_secs(30),
            ),
            DbPool::Postgres(_) => {
                let schema = pg_schema
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("public")
                    .to_string();
                let lease_store = Arc::new(StoragePostgresLeaseStore {
                    storage: storage.clone(),
                });
                (
                    Arc::new(PostgresDispatchLease::new(lease_store, schema)),
                    Duration::from_secs(10),
                )
            }
        };

    let presence_refresher = Arc::new(StoragePresenceRefresher::new(
        storage.clone(),
        Arc::clone(&manager),
    ));
    let presence_runner = Arc::new(Mutex::new(Some(PresenceRunner::start(
        presence_refresher,
        Duration::from_secs(30),
    ))));
    let presence_slot = Arc::clone(&presence_runner);
    let request_presence: SessionActivityCallback = Arc::new(move |sid: &str| {
        if let Ok(guard) = presence_slot.lock() {
            if let Some(ref runner) = *guard {
                runner.request_session_refresh(sid.to_string());
            }
        }
    });
    manager.set_activity_callback(Arc::clone(&request_presence));

    let effective_images_root = images_root.unwrap_or_else(|| user_root.join("data").join("rooms"));
    let coord = Arc::new(
        StorageDeliveryCoordinator::new(storage, Arc::clone(&manager))
            .with_images_root(effective_images_root)
            .with_external_sessions(external_sessions),
    );
    coord.set_request_presence(request_presence);
    let runner = DeliveryRunner::start(
        coord,
        dispatch_lock,
        DeliveryRunnerConfig {
            concurrency: 4,
            poll_interval: Duration::from_millis(150),
            lock_verify_interval,
            complete_delay: Duration::from_millis(50),
            ..Default::default()
        },
    );
    adapter.set_dispatcher_wake(runner.wake_handle());
    let delivery_runner = Some(runner);

    (
        adapter,
        RuntimeBackgroundHandle {
            manager,
            delivery_runner,
            presence_runner,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_domain::models::{
        Channel, ChannelStatus, Member, MemberKind, Message, Presence, Room, Session, WorkspaceKind,
    };
    use conflua_domain::tsid::new_tsid;
    use conflua_runtimes::traits::{DeliveryReceipt, SubmissionMethod as RtSubmissionMethod};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, PublishOutcome};
    use tempfile::tempdir;

    #[tokio::test]
    async fn storage_delivery_coordinator_probes_claims_atomically_and_completes_with_event() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("coord.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        let room = Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: dir.path().to_string_lossy().to_string(),
            raw_workspace_path: dir.path().to_string_lossy().to_string(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
        };
        storage.insert_room(&room).await.unwrap();
        let ch = Channel {
            id: "c1".into(),
            room_id: "r1".into(),
            name: "general".into(),
            description: String::new(),
            working_path: room.workspace_path.clone(),
            is_default: true,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(now),
            archived_at: None,
        };
        storage.insert_channel(&ch).await.unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess-1".into(),
                    name: "worker".into(),
                    provider: "openai".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-1".into()),
                    group_id: None,
                    name: "Bot".into(),
                    initials: "BO".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let prefs_path = dir.path().join("prefs.json");
        std::fs::write(
            &prefs_path,
            serde_json::to_string(&json!({
                "agents": {
                    "codex": {
                        "path": dir.path().join("missing-codex-bin").to_string_lossy()
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let prefs = Arc::new(PreferencesStore::new(prefs_path));
        let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
        let manager = Arc::new(RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
            prefs_fn,
        ));
        let coord = StorageDeliveryCoordinator::new(storage.clone(), manager);

        // Idle probe returns None without mutating anything.
        assert!(coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .is_none());

        let delivery_id = new_tsid();
        let mut msg = Message {
            id: new_tsid(),
            publication_id: Some("pub-coord-1".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "hello bot".into(),
            capabilities: vec![CapabilityReference::Skill {
                id: "flow".into(),
                name: "Flow".into(),
            }],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: delivery_id.clone(),
                target_member_id: "a1".into(),
                target_session_id: "sess-1".into(),
                client_message_id: "cm-coord-1".into(),
                status: DeliveryStatus::Pending,
                updated_at: now,
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            }],
        };
        let created = match storage
            .publish_message_atomic("r1", "c1", &mut msg)
            .await
            .unwrap()
        {
            PublishOutcome::Created(m) => m,
            PublishOutcome::Existing(_) => panic!("expected created"),
        };

        // Excluded session skips claim.
        let excl = HashSet::from(["sess-1".to_string()]);
        assert!(coord.claim_delivery(&excl).await.unwrap().is_none());

        // Atomic claim transitions to submitting and populates full request payload.
        let claimed = coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .expect("must claim pending delivery");
        assert_eq!(claimed.request.delivery_id, delivery_id);
        assert_eq!(claimed.request.sender, "用户（u1）");
        assert_eq!(claimed.request.recipient, "Bot（a1）");
        assert_eq!(claimed.request.capabilities.len(), 1);
        assert_eq!(claimed.request.capabilities[0].kind, "skill");
        assert!(claimed.request.steer_if_active);
        // Second claim while submitting returns None.
        assert!(coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .is_none());

        // Simulate crash recovery on a second submitting delivery
        let crash_delivery_id = new_tsid();
        let mut crash_msg = Message {
            id: new_tsid(),
            publication_id: Some("pub-coord-crash".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "interrupted".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: crash_delivery_id.clone(),
                target_member_id: "a1".into(),
                target_session_id: "sess-1".into(),
                client_message_id: "cm-coord-crash".into(),
                status: DeliveryStatus::Submitting,
                updated_at: now,
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            }],
        };
        let crash_created = match storage
            .publish_message_atomic("r1", "c1", &mut crash_msg)
            .await
            .unwrap()
        {
            PublishOutcome::Created(m) => m,
            PublishOutcome::Existing(_) => panic!("expected created"),
        };
        coord.recover().await.expect("recover must succeed");
        let crash_loaded = storage
            .find_message("r1", "c1", &crash_created.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(crash_loaded.deliveries[0].status, DeliveryStatus::Unknown);
        assert_eq!(
            crash_loaded.deliveries[0].error.as_deref(),
            Some(conflua_storage::repo::messages::INTERRUPTED_SUBMISSION_ERROR)
        );

        // Complete updates delivery + appends room_event atomically.
        let before_ev = storage.latest_event_id("r1", "c1").await.unwrap();
        coord
            .complete(DeliveryOutcome {
                delivery_id: delivery_id.clone(),
                target_session_id: "sess-1".into(),
                kind: DeliveryOutcomeKind::Submitted,
                receipt: Some(DeliveryReceipt {
                    submission_id: "sub-coord-1".into(),
                    method: RtSubmissionMethod::Queue,
                    raw: json!({ "ok": true }),
                }),
                error: None,
            })
            .await;

        let loaded = storage
            .find_message("r1", "c1", &created.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.deliveries[0].status, DeliveryStatus::Queued);
        assert_eq!(
            loaded.deliveries[0].queued_submission_id.as_deref(),
            Some("sub-coord-1")
        );
        assert_eq!(
            loaded.deliveries[0].note.as_deref(),
            Some(ACTIVATION_UNKNOWN_NOTE)
        );
        let events = storage
            .list_room_events_after("r1", "c1", before_ev, 10)
            .await
            .unwrap();
        assert_eq!(events.len(), 2);
        assert!(events
            .iter()
            .all(|ev| ev.kind == "delivery" && ev.entity_id == delivery_id));

        storage.pool().close().await;
    }

    #[tokio::test]
    async fn start_live_runtimes_wires_dispatcher_wake_handle() {
        let dir = tempdir().unwrap();
        let data_dir = dir.path().join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let db_path = data_dir.join("conflua.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));

        let (adapter, handle) = start_live_runtimes_with_schema(
            "http://127.0.0.1:0",
            dir.path().to_path_buf(),
            storage.clone(),
            prefs,
            None,
        );
        assert!(
            adapter.dispatcher_wake.lock().unwrap().is_some(),
            "start_live_runtimes must wire DeliveryRunner::wake_handle() into LiveRuntimeAdapter"
        );
        adapter.wake_dispatcher();
        handle.shutdown().await;
        storage.pool().close().await;
    }

    #[tokio::test]
    async fn delivery_outcome_4_state_classification_and_presence_refresher_work() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("phase5_coord.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess-agy".into(),
                    name: "Agy".into(),
                    provider: "antigravity".into(),
                    runtime: "antigravity".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "User".into(),
                    initials: "U".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-agy".into()),
                    group_id: None,
                    name: "AgyBot".into(),
                    initials: "AB".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "antigravity".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));
        let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
        let manager = Arc::new(RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
            prefs_fn,
        ));
        let coord = StorageDeliveryCoordinator::new(storage.clone(), Arc::clone(&manager));
        let presence_pings: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let pings_clone = Arc::clone(&presence_pings);
        coord.set_request_presence(Arc::new(move |sid: &str| {
            pings_clone.lock().unwrap().push(sid.to_string());
        }));

        // Verify exponential backoff sequence: 1, 2, 4, 8, 16, 30, 30
        let seq: Vec<i64> = (0..7)
            .map(|_| coord.next_defer_backoff_seconds("d-backoff"))
            .collect();
        assert_eq!(seq, vec![1, 2, 4, 8, 16, 30, 30]);

        let publish_one = |id: &str, pub_id: &str| {
            let storage = storage.clone();
            let id = id.to_string();
            let pub_id = pub_id.to_string();
            async move {
                let mut msg = Message {
                    id: format!("m-{id}"),
                    publication_id: Some(pub_id),
                    seq: 0,
                    sender_id: "u1".into(),
                    sender_name: "User".into(),
                    content: format!("msg {id}"),
                    capabilities: vec![],
                    mentioned_member_ids: vec!["a1".into()],
                    mentioned_group_ids: vec![],
                    group_mentions: vec![],
                    recipient_ids: vec!["a1".into()],
                    reply_to_message_id: None,
                    created_at: now,
                    deliveries: vec![Delivery {
                        id: id.clone(),
                        target_member_id: "a1".into(),
                        target_session_id: "sess-agy".into(),
                        client_message_id: format!("cm-{id}"),
                        status: DeliveryStatus::Pending,
                        updated_at: now,
                        deleted_at: None,
                        queued_at: None,
                        received_at: None,
                        received_item_id: None,
                        received_turn_id: None,
                        activation_attempted_at: None,
                        note: None,
                        queued_submission_id: None,
                        receipt: None,
                        error: None,
                        submission_method: None,
                        steered_turn_id: None,
                        delivery_mode: conflua_domain::models::DeliveryMode::Push,
                    }],
                };
                storage
                    .publish_message_atomic("r1", "c1", &mut msg)
                    .await
                    .unwrap();
            }
        };

        // 1. Prompt Submitted -> Received + submission_method=Prompt + wakes presence refresh!
        publish_one("d-prompt", "pub-p1").await;
        let c1 = coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c1.request.delivery_id, "d-prompt");
        coord
            .complete(DeliveryOutcome {
                delivery_id: "d-prompt".into(),
                target_session_id: "sess-agy".into(),
                kind: DeliveryOutcomeKind::Submitted,
                receipt: Some(DeliveryReceipt {
                    submission_id: "acp-turn-1".into(),
                    method: RtSubmissionMethod::Prompt,
                    raw: json!({ "accepted": true }),
                }),
                error: None,
            })
            .await;
        let m_prompt = storage
            .find_message("r1", "c1", "m-d-prompt")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(m_prompt.deliveries[0].status, DeliveryStatus::Received);
        assert_eq!(
            m_prompt.deliveries[0].submission_method,
            Some(SubmissionMethod::Prompt)
        );
        assert_eq!(
            m_prompt.deliveries[0].received_turn_id.as_deref(),
            Some("acp-turn-1")
        );
        assert_eq!(presence_pings.lock().unwrap().as_slice(), &["sess-agy"]);

        // 2. Deferred -> reverts to Pending with retry note (NOT Rejected)!
        publish_one("d-defer", "pub-p2").await;
        let c2 = coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c2.request.delivery_id, "d-defer");
        coord
            .complete(DeliveryOutcome {
                delivery_id: "d-defer".into(),
                target_session_id: "sess-agy".into(),
                kind: DeliveryOutcomeKind::Deferred,
                receipt: None,
                error: Some("等待当前会话轮次结束后投递".into()),
            })
            .await;
        let m_defer = storage
            .find_message("r1", "c1", "m-d-defer")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(m_defer.deliveries[0].status, DeliveryStatus::Pending);
        assert_eq!(
            m_defer.deliveries[0].note.as_deref(),
            Some("等待当前会话轮次结束后投递")
        );

        // 3. Unknown -> DeliveryStatus::Unknown
        publish_one("d-unk", "pub-p3").await;
        let c3 = coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c3.request.delivery_id, "d-unk");
        coord
            .complete(DeliveryOutcome {
                delivery_id: "d-unk".into(),
                target_session_id: "sess-agy".into(),
                kind: DeliveryOutcomeKind::Unknown,
                receipt: None,
                error: Some(UNCERTAIN_SUBMISSION_ERROR.into()),
            })
            .await;
        let m_unk = storage
            .find_message("r1", "c1", "m-d-unk")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(m_unk.deliveries[0].status, DeliveryStatus::Unknown);

        // 4. Rejected -> DeliveryStatus::Rejected
        publish_one("d-rej", "pub-p4").await;
        let c4 = coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c4.request.delivery_id, "d-rej");
        coord
            .complete(DeliveryOutcome {
                delivery_id: "d-rej".into(),
                target_session_id: "sess-agy".into(),
                kind: DeliveryOutcomeKind::Rejected,
                receipt: None,
                error: Some("bad input".into()),
            })
            .await;
        let m_rej = storage
            .find_message("r1", "c1", "m-d-rej")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(m_rej.deliveries[0].status, DeliveryStatus::Rejected);

        // 5. StoragePresenceRefresher transitions unmanaged ACP session to Offline once, then is no-op.
        let refresher = StoragePresenceRefresher::new(storage.clone(), Arc::clone(&manager));
        let ev_before = storage.latest_event_id("r1", "c1").await.unwrap();
        refresher.refresh_session("sess-agy").await;
        let member_after = storage
            .find_member("r1", "c1", "a1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(member_after.presence, Presence::Offline);
        let ev_after_first = storage.latest_event_id("r1", "c1").await.unwrap();
        assert!(ev_after_first > ev_before);

        // Second refresh with unchanged presence & activity must NOT write redundant room events.
        refresher.refresh_all(false).await;
        let ev_after_second = storage.latest_event_id("r1", "c1").await.unwrap();
        assert_eq!(ev_after_second, ev_after_first);

        storage.pool().close().await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn codex_rename_queue_activation_and_observe_reconcile_end_to_end() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let workspace = dir.path().join("ws");
        std::fs::create_dir_all(&workspace).unwrap();
        let state_file = dir.path().join("stub_codex_state.json");
        let stub_script = dir.path().join("stub-codex");

        let sid_main = "11111111-1111-4111-8111-111111111111";
        let sid_unpersisted = "22222222-2222-4222-8222-222222222222";
        let sid_rejected = "33333333-3333-4333-8333-333333333333";

        let initial_state = json!({
            "threads": {
                sid_main: {
                    "id": sid_main,
                    "modelProvider": "openai",
                    "status": { "type": "idle" },
                    "name": "Main Thread",
                    "preview": "Main Thread",
                    "model": "gpt-5.4",
                    "cwd": workspace.to_string_lossy(),
                    "archived": false,
                    "loaded": true,
                    "unpersisted": false,
                    "queue": [
                        { "id": "qs-act-1", "clientUserMessageId": "cm-act-1" }
                    ],
                    "items": []
                },
                sid_unpersisted: {
                    "id": sid_unpersisted,
                    "modelProvider": "openai",
                    "status": { "type": "idle" },
                    "name": "Fresh Unpersisted",
                    "preview": "Fresh Unpersisted",
                    "model": "gpt-5.4",
                    "cwd": workspace.to_string_lossy(),
                    "archived": false,
                    "loaded": true,
                    "unpersisted": true,
                    "queue": [],
                    "items": []
                },
                sid_rejected: {
                    "id": sid_rejected,
                    "modelProvider": "openai",
                    "status": { "type": "idle" },
                    "name": "Locked Thread",
                    "preview": "Locked Thread",
                    "model": "gpt-5.4",
                    "cwd": workspace.to_string_lossy(),
                    "archived": false,
                    "loaded": true,
                    "rejectRename": true,
                    "queue": [],
                    "items": []
                }
            },
            "turnSeq": 0
        });
        std::fs::write(&state_file, serde_json::to_string(&initial_state).unwrap()).unwrap();

        let script = format!(
            r#"#!/usr/bin/env python3
import json
import sys
from pathlib import Path

STATE = Path({state_path:?})

if "--version" in sys.argv:
    print("codex-cli 0.99.0")
    raise SystemExit(0)

def load():
    return json.loads(STATE.read_text(encoding="utf-8"))

def save(st):
    STATE.write_text(json.dumps(st), encoding="utf-8")

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialized" or req_id is None:
        continue
    st = load()
    threads = st["threads"]
    resp = None
    if method == "initialize":
        resp = {{"result": {{"serverInfo": {{"name": "stub-codex"}}}}}}
    elif method == "thread/list":
        want_archived = params.get("archived")
        rows = [
            th
            for th in threads.values()
            if want_archived is None or bool(th.get("archived", False)) == bool(want_archived)
        ]
        resp = {{"result": {{"data": rows, "nextCursor": None}}}}
    elif method == "thread/loaded/list":
        loaded = [tid for tid, th in threads.items() if th.get("loaded")]
        resp = {{"result": {{"data": loaded}}}}
    elif method == "thread/read":
        tid = params.get("threadId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        elif th.get("unpersisted"):
            resp = {{"error": {{"code": -32600, "message": f"no rollout found for thread id {{tid}}"}}}}
        else:
            resp = {{"result": {{"thread": th}}}}
    elif method == "thread/name/set":
        tid = params.get("threadId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        elif th.get("rejectRename"):
            resp = {{"error": {{"code": -32001, "message": "rename forbidden by policy"}}}}
        else:
            th["name"] = params.get("name", th.get("name", ""))
            save(st)
            resp = {{"result": {{}}}}
    elif method == "thread/queue/list":
        tid = params.get("threadId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        else:
            resp = {{"result": {{"data": th.get("queue", []), "nextCursor": None}}}}
    elif method == "thread/queue/start":
        tid = params.get("threadId", "")
        qsid = params.get("queuedSubmissionId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        else:
            queue = th.get("queue", [])
            idx = next((i for i, row in enumerate(queue) if row.get("id") == qsid), None)
            if idx is None:
                resp = {{"error": {{"code": -32002, "message": "queued item not found"}}}}
            else:
                popped = queue.pop(idx)
                st["turnSeq"] = int(st.get("turnSeq", 0)) + 1
                seq = st["turnSeq"]
                turn_id = f"turn-stub-{{seq}}"
                item_id = f"item-stub-{{seq}}"
                th.setdefault("items", []).insert(0, {{
                    "turnId": turn_id,
                    "item": {{
                        "type": "userMessage",
                        "id": item_id,
                        "clientId": popped.get("clientUserMessageId"),
                    }},
                }})
                save(st)
                resp = {{"result": {{"turn": {{"id": turn_id}}}}}}
    elif method == "thread/items/list":
        tid = params.get("threadId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        else:
            resp = {{"result": {{"data": th.get("items", []), "nextCursor": None}}}}
    else:
        resp = {{"result": {{}}}}

    out = {{"jsonrpc": "2.0", "id": req_id}}
    out.update(resp)
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
"#,
            state_path = state_file.to_string_lossy()
        );
        std::fs::write(&stub_script, script).unwrap();
        let mut perms = std::fs::metadata(&stub_script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&stub_script, perms).unwrap();

        let prefs_path = dir.path().join("prefs.json");
        std::fs::write(
            &prefs_path,
            serde_json::to_string(&json!({
                "agents": {
                    "codex": {
                        "path": stub_script.to_string_lossy()
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let prefs = Arc::new(PreferencesStore::new(prefs_path));
        let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
        let manager = Arc::new(RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
            prefs_fn,
        ));
        let adapter = LiveRuntimeAdapter::new(Arc::clone(&manager));

        // 1. LiveRuntimeAdapter::rename_session handles unpersisted loaded thread + error mappings.
        let renamed = adapter
            .rename_session(sid_unpersisted, "Renamed Unpersisted")
            .await
            .expect("unpersisted loaded thread rename must succeed");
        assert_eq!(renamed["id"], sid_unpersisted);
        assert_eq!(renamed["name"], "Renamed Unpersisted");
        assert_eq!(renamed["runtime"], "codex");
        assert_eq!(renamed["canRename"], true);

        let not_found_err = adapter
            .rename_session("99999999-9999-4999-8999-999999999999", "Nope")
            .await
            .unwrap_err();
        assert_eq!(not_found_err.code, "session_not_found");

        let rejected_err = adapter
            .rename_session(sid_rejected, "Blocked")
            .await
            .unwrap_err();
        assert_eq!(rejected_err.code, "session_rename_rejected");
        assert!(rejected_err.message.contains("rename forbidden by policy"));

        // 2. StorageDeliveryCoordinator: complete() auto-activation + observe() queued -> received.
        let db_path = dir.path().join("reconcile.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: workspace.to_string_lossy().to_string(),
                raw_workspace_path: workspace.to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "general".into(),
                description: String::new(),
                working_path: workspace.to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: sid_main.into(),
                    name: "Main Thread".into(),
                    provider: "openai".into(),
                    runtime: "codex".into(),
                    model: Some("gpt-5.4".into()),
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "User".into(),
                    initials: "U".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some(sid_main.into()),
                    group_id: None,
                    name: "CodexBot".into(),
                    initials: "CB".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let coord = StorageDeliveryCoordinator::new(storage.clone(), Arc::clone(&manager));
        let presence_pings: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let pings_clone = Arc::clone(&presence_pings);
        coord.set_request_presence(Arc::new(move |sid: &str| {
            pings_clone.lock().unwrap().push(sid.to_string());
        }));

        let mut msg1 = Message {
            id: "m-act-1".into(),
            publication_id: Some("pub-act-1".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "User".into(),
            content: "hello codex".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: "d-act-1".into(),
                target_member_id: "a1".into(),
                target_session_id: sid_main.into(),
                client_message_id: "cm-act-1".into(),
                status: DeliveryStatus::Pending,
                updated_at: now,
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            }],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut msg1)
            .await
            .unwrap();

        let claimed = coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .expect("must claim d-act-1");
        assert!(claimed.request.steer_if_active);

        // complete() persists Queued and immediately triggers activate_after_submission().
        coord
            .complete(DeliveryOutcome {
                delivery_id: "d-act-1".into(),
                target_session_id: sid_main.into(),
                kind: DeliveryOutcomeKind::Submitted,
                receipt: Some(DeliveryReceipt {
                    submission_id: "qs-act-1".into(),
                    method: RtSubmissionMethod::Queue,
                    raw: json!({ "id": "qs-act-1", "clientUserMessageId": "cm-act-1" }),
                }),
                error: None,
            })
            .await;

        let after_complete = storage
            .find_message("r1", "c1", "m-act-1")
            .await
            .unwrap()
            .unwrap();
        let d1 = &after_complete.deliveries[0];
        assert_eq!(d1.status, DeliveryStatus::Queued);
        assert!(
            d1.activation_attempted_at.is_some(),
            "complete() must claim one-time queue activation"
        );
        assert_eq!(d1.note.as_deref(), Some(ACTIVATION_REQUESTED_NOTE));
        assert_eq!(presence_pings.lock().unwrap().as_slice(), &[sid_main]);

        // unconfirmed_inputs() reports cm-act-1; observe() reconciles Queued -> Received.
        let unconfirmed = coord.unconfirmed_inputs().await.unwrap();
        assert_eq!(
            unconfirmed.get(sid_main).map(Vec::as_slice),
            Some(["cm-act-1".to_string()].as_slice())
        );

        coord
            .observe(sid_main.into(), vec!["cm-act-1".into()])
            .await;
        let after_observe = storage
            .find_message("r1", "c1", "m-act-1")
            .await
            .unwrap()
            .unwrap();
        let d1_rec = &after_observe.deliveries[0];
        assert_eq!(d1_rec.status, DeliveryStatus::Received);
        assert!(d1_rec.received_at.is_some());
        assert_eq!(d1_rec.received_item_id.as_deref(), Some("item-stub-1"));
        assert_eq!(d1_rec.received_turn_id.as_deref(), Some("turn-stub-1"));
        assert_eq!(presence_pings.lock().unwrap().len(), 2);
        assert!(coord.unconfirmed_inputs().await.unwrap().is_empty());

        // 3. Unknown -> Queued (via observe_queue) -> busy cooldown -> idle check_activation -> Received.
        let mut st: Value =
            serde_json::from_str(&std::fs::read_to_string(&state_file).unwrap()).unwrap();
        st["threads"][sid_main]["status"] = json!({ "type": "active" });
        st["threads"][sid_main]["queue"] =
            json!([{ "id": "qs-unk-2", "clientUserMessageId": "cm-unk-2" }]);
        std::fs::write(&state_file, serde_json::to_string(&st).unwrap()).unwrap();

        let mut msg2 = Message {
            id: "m-unk-2".into(),
            publication_id: Some("pub-unk-2".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "User".into(),
            content: "uncertain codex".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: "d-unk-2".into(),
                target_member_id: "a1".into(),
                target_session_id: sid_main.into(),
                client_message_id: "cm-unk-2".into(),
                status: DeliveryStatus::Unknown,
                updated_at: now,
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: Some(UNCERTAIN_SUBMISSION_ERROR.into()),
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            }],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut msg2)
            .await
            .unwrap();

        // observe() recovers Unknown -> Queued via thread/queue/list.
        coord
            .observe(sid_main.into(), vec!["cm-unk-2".into()])
            .await;
        let d2_queued = storage
            .find_message("r1", "c1", "m-unk-2")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(d2_queued.deliveries[0].status, DeliveryStatus::Queued);
        assert_eq!(
            d2_queued.deliveries[0].queued_submission_id.as_deref(),
            Some("qs-unk-2")
        );

        // claim_activation claims d-unk-2 once and enforces cooldown on immediate repeat.
        let act_work = coord
            .claim_activation(&HashSet::new())
            .await
            .unwrap()
            .expect("must claim queued activation candidate");
        assert_eq!(act_work.delivery_id, "d-unk-2");
        assert!(
            coord
                .claim_activation(&HashSet::new())
                .await
                .unwrap()
                .is_none(),
            "cooldown must prevent tight-loop activation checks while session is busy"
        );

        // check_activation while session is active writes QUEUED_NOTE without claiming activation.
        coord.check_activation(act_work).await;
        let d2_busy = storage
            .find_message("r1", "c1", "m-unk-2")
            .await
            .unwrap()
            .unwrap();
        assert!(d2_busy.deliveries[0].activation_attempted_at.is_none());
        assert_eq!(d2_busy.deliveries[0].note.as_deref(), Some(QUEUED_NOTE));

        // Once session turns idle and cooldown elapses, claim_activation + check_activation fires!
        st["threads"][sid_main]["status"] = json!({ "type": "idle" });
        std::fs::write(&state_file, serde_json::to_string(&st).unwrap()).unwrap();
        coord.activation_checked_at.lock().unwrap().clear();

        let act_work_2 = coord
            .claim_activation(&HashSet::new())
            .await
            .unwrap()
            .expect("must claim activation after cooldown");
        coord.check_activation(act_work_2).await;
        let d2_act = storage
            .find_message("r1", "c1", "m-unk-2")
            .await
            .unwrap()
            .unwrap();
        assert!(d2_act.deliveries[0].activation_attempted_at.is_some());
        assert_eq!(
            d2_act.deliveries[0].note.as_deref(),
            Some(ACTIVATION_REQUESTED_NOTE)
        );

        // Final observe() confirms d-unk-2 as Received.
        coord
            .observe(sid_main.into(), vec!["cm-unk-2".into()])
            .await;
        let d2_rec = storage
            .find_message("r1", "c1", "m-unk-2")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(d2_rec.deliveries[0].status, DeliveryStatus::Received);
        assert_eq!(
            d2_rec.deliveries[0].received_item_id.as_deref(),
            Some("item-stub-2")
        );
        assert_eq!(
            d2_rec.deliveries[0].received_turn_id.as_deref(),
            Some("turn-stub-2")
        );

        manager.shutdown().await;
        storage.pool().close().await;
    }

    #[test]
    fn project_delivery_content_and_images_enforces_sandbox_and_rewrites_managed_urls() {
        let dir = tempfile::tempdir().unwrap();
        let images_root = dir.path().join("rooms");
        let ws = dir.path().join("ws");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let room_id = "0SPG4GVGC02Y3";
        let channel_id = "0SPG4GVGG03HG";
        let mut png_bytes = Vec::new();
        image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_pixel(
            1,
            1,
            image::Rgba([255, 0, 0, 255]),
        )
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
        let store = LocalImageStore::new(
            &images_root,
            Some(channel_id.into()),
            DEFAULT_MAX_IMAGE_BYTES,
        )
        .unwrap();
        let saved = store.save(room_id, &png_bytes).unwrap();
        std::fs::write(ws.join("shot.png"), &png_bytes).unwrap();
        std::fs::write(ws.join("vector.svg"), b"<svg/>").unwrap();
        std::fs::write(outside.join("secret.png"), &png_bytes).unwrap();

        let managed_url = format!("/api/channel/{channel_id}/image/{}", saved.id);
        let content = format!(
            "![m1]({managed_url}) ![m2]({managed_url}) ![ok](shot.png) \
             ![dup](shot.png) ![svg](vector.svg) ![esc](../outside/secret.png) \
             ![enc](%2e%2e/outside/secret.png) `![code](shot.png)`"
        );

        let (projected, images) = project_delivery_content_and_images(
            Some(&images_root),
            room_id,
            channel_id,
            &content,
            &ws.to_string_lossy(),
        );
        assert!(!projected.contains(&managed_url));
        assert!(projected.contains(&format!("/{}.png", saved.id)));
        assert!(!projected.contains(r"\\?\"));
        assert_eq!(
            images.len(),
            2,
            "expected managed + shot.png only: {images:?}"
        );
        assert!(images[0].path.ends_with(&format!("/{}.png", saved.id)));
        assert!(images[1].path.ends_with("/shot.png"));
        assert_eq!(images[0].media_type, "image/png");
        assert_eq!(images[1].media_type, "image/png");
    }

    #[tokio::test]
    async fn coordinator_skips_pull_and_external_and_defers_external_collision_without_spawn() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("collision-guard.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "Room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "general".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();

        let ext_sid = "0194f1c1-1111-7000-8000-000000000101";
        let managed_collide_sid = "0194f1c1-1111-7000-8000-000000000102";
        for (sid, mid, mode) in [
            (ext_sid, "m-ext", HostingMode::External),
            (managed_collide_sid, "m-collide", HostingMode::Managed),
        ] {
            storage
                .upsert_session(
                    "r1",
                    &Session {
                        id: sid.into(),
                        name: mid.into(),
                        provider: "antigravity".into(),
                        runtime: "antigravity".into(),
                        model: None,
                        reasoning_effort: None,
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: false,
                    },
                )
                .await
                .unwrap();
            storage
                .insert_member(
                    "r1",
                    "c1",
                    &Member {
                        id: mid.into(),
                        kind: MemberKind::Agent,
                        session_id: Some(sid.into()),
                        group_id: None,
                        name: mid.into(),
                        initials: "AG".into(),
                        presence: Presence::Available,
                        activity: if mode == HostingMode::External {
                            "外部会话待拉取".into()
                        } else {
                            "idle".into()
                        },
                        activity_source: "antigravity".into(),
                        observed_at: Some(now),
                        deleted_at: None,
                        hosting_mode: mode,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
        }
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "user".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        // Publish a pull delivery for m-ext -> must NEVER be claimed by coordinator.
        let mut pull_msg = Message {
            id: new_tsid(),
            publication_id: Some("pub-pull".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "@m-ext ping".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["m-ext".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["m-ext".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: "d-pull".into(),
                target_member_id: "m-ext".into(),
                target_session_id: ext_sid.into(),
                client_message_id: "cm-pull".into(),
                status: DeliveryStatus::Queued,
                updated_at: now,
                deleted_at: None,
                queued_at: Some(now),
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: DeliveryMode::Pull,
            }],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut pull_msg)
            .await
            .unwrap();

        let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));
        let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
        let cfg = RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf());
        let manager = Arc::new(RuntimeManager::new(cfg, prefs_fn));
        let tracker = ExternalSessionTracker::default();
        let coord = StorageDeliveryCoordinator::new(storage.clone(), Arc::clone(&manager))
            .with_external_sessions(tracker.clone());

        assert!(coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .is_none());

        // Publish a managed push delivery for m-collide, but mark its session recently active
        // in ExternalSessionTracker -> submit() must defer WITHOUT invoking manager.deliver()!
        tracker.mark_seen(managed_collide_sid);
        let mut collide_msg = Message {
            id: new_tsid(),
            publication_id: Some("pub-collide".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "@m-collide ping".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["m-collide".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["m-collide".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: "d-collide".into(),
                target_member_id: "m-collide".into(),
                target_session_id: managed_collide_sid.into(),
                client_message_id: "cm-collide".into(),
                status: DeliveryStatus::Pending,
                updated_at: now,
                deleted_at: None,
                queued_at: None,
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: None,
                receipt: None,
                error: None,
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: DeliveryMode::Push,
            }],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut collide_msg)
            .await
            .unwrap();

        let claimed = coord
            .claim_delivery(&HashSet::new())
            .await
            .unwrap()
            .expect("managed delivery should be claimed before submit guard");
        let outcome = coord
            .submit(claimed)
            .await
            .expect("collision guard must return Deferred outcome");
        assert_eq!(outcome.kind, DeliveryOutcomeKind::Deferred);
        assert_eq!(
            outcome.error.as_deref(),
            Some(EXTERNAL_SESSION_COLLISION_NOTE)
        );

        coord.complete(outcome).await;
        let reloaded = storage
            .find_message("r1", "c1", &collide_msg.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reloaded.deliveries[0].status, DeliveryStatus::Pending);
        assert_eq!(
            reloaded.deliveries[0].note.as_deref(),
            Some(EXTERNAL_SESSION_COLLISION_NOTE)
        );

        // StoragePresenceRefresher must skip external members and NOT overwrite them to Offline.
        let refresher = StoragePresenceRefresher::new(storage.clone(), Arc::clone(&manager));
        refresher.refresh_all(true).await;
        refresher.refresh_session(ext_sid).await;
        let ext_after = storage
            .find_member("r1", "c1", "m-ext")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ext_after.presence, Presence::Available);
        assert_eq!(ext_after.activity, "外部会话待拉取");
    }

    #[tokio::test]
    async fn start_live_runtimes_shares_external_session_tracker_with_app_state() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("shared-tracker.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));

        let (adapter, handle) = start_live_runtimes_with_schema(
            "http://127.0.0.1:9081",
            dir.path().to_path_buf(),
            storage.clone(),
            prefs,
            None,
        );
        let state = crate::state::AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap()
        .with_runtime_adapter(adapter.clone());

        let sid = "0194f1c1-1111-7000-8000-000000000777";
        state.external_sessions.mark_seen(sid);
        assert!(adapter.external_sessions().is_recently_active(sid));

        handle.shutdown().await;
    }

    #[test]
    fn resolve_sqlite_dispatch_lock_path_prefers_actual_db_path() {
        let user_root = std::path::Path::new("/tmp/dev-data");
        let custom_db = std::path::Path::new("/tmp/dev-data/conflua.db");
        assert_eq!(
            resolve_sqlite_dispatch_lock_path(user_root, Some(custom_db)),
            custom_db.to_path_buf()
        );
        assert_eq!(
            resolve_sqlite_dispatch_lock_path(user_root, None),
            user_root.join("data").join("conflua.db")
        );
    }
}
