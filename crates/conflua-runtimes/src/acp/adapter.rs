use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::{Duration, Instant};

use conflua_domain::VERSION;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::acp::dialect::{AcpDialect, AcpOpenState};
use crate::acp::rpc::{AcpCloseHandler, AcpNotificationHandler, AcpRpcClient};
use crate::process::https_proxy_overrides;
use crate::terminal::{TerminalActivityEvent, TerminalHub, TerminalTurnStatus};
use crate::traits::{
    build_conflua_mcp_server, AgentRuntimeAdapter, BoxFuture, DeliveryReceipt, DeliveryRequest,
    InterruptResult, ModelInfo, RuntimeError, RuntimeKind, RuntimeResult, SessionActivityCallback,
    SessionInfo, SessionStatus, SubmissionMethod, CONFLUA_SYSTEM_PROMPT_APPEND,
};

#[derive(Debug, Clone)]
pub struct AcpLaunchConfig {
    pub command: Vec<String>,
    pub cli_executable: String,
    pub conflua_url: String,
    pub timeout: Duration,
    pub permission: String,
    pub https_proxy: String,
    pub model_cache_ttl: Duration,
}

impl AcpLaunchConfig {
    pub fn new(command: Vec<String>, conflua_url: impl Into<String>) -> Self {
        Self {
            command,
            cli_executable: "conflua-cli".into(),
            conflua_url: conflua_url.into(),
            timeout: Duration::from_secs(30),
            permission: "full-access".into(),
            https_proxy: String::new(),
            model_cache_ttl: Duration::from_secs(60),
        }
    }
}

struct CachedModels {
    fetched_at: Instant,
    models: Vec<ModelInfo>,
}

#[derive(Default)]
struct PromptTracker {
    sending: usize,
    active: HashSet<u64>,
}

impl PromptTracker {
    fn is_busy(&self) -> bool {
        self.sending > 0 || !self.active.is_empty()
    }
}

fn activity_label(runtime: RuntimeKind, status: SessionStatus) -> String {
    match (runtime, status) {
        (RuntimeKind::Antigravity, SessionStatus::Active) => {
            "Antigravity 会话忙碌，消息可直接投递".into()
        }
        (RuntimeKind::Antigravity, SessionStatus::Idle) => "Antigravity 会话空闲".into(),
        (RuntimeKind::Antigravity, _) => {
            "Antigravity 会话离线，当前未建立托管连接；可恢复会话或发送消息自动接管".into()
        }
        (RuntimeKind::Grok, SessionStatus::Active) => {
            "Grok Build 会话忙碌，消息将在当前轮次结束后投递".into()
        }
        (RuntimeKind::Grok, SessionStatus::Idle) => "Grok Build 会话空闲".into(),
        (RuntimeKind::Grok, _) => "Grok Build 会话离线；可恢复会话或发送消息建立托管连接".into(),
        (_, SessionStatus::Active) => "会话忙碌".into(),
        (_, SessionStatus::Idle) => "会话空闲".into(),
        (_, _) => "会话离线".into(),
    }
}

fn invoke_activity(slot: &RwLock<Option<SessionActivityCallback>>, session_id: &str) {
    let cb = slot.read().ok().and_then(|g| g.clone());
    if let Some(callback) = cb {
        callback(session_id);
    }
}

/// Per-session isolated ACP worker owning a dedicated subprocess (`AcpRpcClient`),
/// open state, working directory, and non-blocking active prompt tracker.
struct ManagedAcpSession {
    session_id: String,
    cwd: String,
    runtime: RuntimeKind,
    allow_busy: bool,
    rpc: Arc<AcpRpcClient>,
    state: StdMutex<AcpOpenState>,
    prompts: Arc<StdMutex<PromptTracker>>,
    activity_cb: Arc<RwLock<Option<SessionActivityCallback>>>,
    terminal_hub: Option<TerminalHub>,
}

impl ManagedAcpSession {
    fn is_alive(&self) -> bool {
        !self.rpc.is_closed()
    }

    fn is_busy(&self) -> bool {
        self.prompts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_busy()
    }

    fn last_active_prompt_id(&self) -> Option<u64> {
        self.prompts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active
            .iter()
            .copied()
            .max()
    }

    fn status(&self) -> SessionStatus {
        if !self.is_alive() {
            SessionStatus::Unavailable
        } else if self.is_busy() {
            SessionStatus::Active
        } else {
            SessionStatus::Idle
        }
    }

    fn open_state(&self) -> AcpOpenState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_open_state(&self, next: AcpOpenState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = next;
    }

    async fn submit_prompt(&self, text: String) -> RuntimeResult<DeliveryReceipt> {
        let was_empty = {
            let mut tracker = self.prompts.lock().unwrap_or_else(|e| e.into_inner());
            let empty = !tracker.is_busy();
            if !self.allow_busy && !empty {
                return Err(RuntimeError::DeliveryDeferred {
                    runtime: self.runtime.as_str().to_string(),
                    message: "等待当前会话轮次结束后投递".into(),
                });
            }
            tracker.sending += 1;
            empty
        };

        if was_empty {
            invoke_activity(&self.activity_cb, &self.session_id);
        }

        let started = Instant::now();
        let send_res = self
            .rpc
            .send_request(
                "session/prompt",
                json!({
                    "sessionId": self.session_id,
                    "prompt": [{ "type": "text", "text": text }],
                }),
            )
            .await;

        let (req_id, rx) = match send_res {
            Ok(pair) => pair,
            Err(err) => {
                let became_idle = {
                    let mut tracker = self.prompts.lock().unwrap_or_else(|e| e.into_inner());
                    tracker.sending = tracker.sending.saturating_sub(1);
                    !tracker.is_busy()
                };
                if became_idle {
                    invoke_activity(&self.activity_cb, &self.session_id);
                }
                return Err(err);
            }
        };

        {
            let mut tracker = self.prompts.lock().unwrap_or_else(|e| e.into_inner());
            tracker.sending = tracker.sending.saturating_sub(1);
            tracker.active.insert(req_id);
        }

        let turn_id = format!("acp-{req_id}");
        if let Some(ref hub) = self.terminal_hub {
            let _ = hub.append_event(
                &self.session_id,
                TerminalActivityEvent::TurnStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: turn_id.clone(),
                    prompt: Some(text),
                    has_images: Some(false),
                },
            );
        }

        let prompts_bg = Arc::clone(&self.prompts);
        let activity_bg = Arc::clone(&self.activity_cb);
        let hub_bg = self.terminal_hub.clone();
        let sid_bg = self.session_id.clone();
        let turn_id_bg = turn_id.clone();
        tokio::spawn(async move {
            // Intentionally await without a 30s timeout: ACP agent turns may run arbitrarily long.
            let outcome = rx.await;
            let duration_ms = started.elapsed().as_millis() as i64;
            let (status, error) = match outcome {
                Ok(Ok(result)) => {
                    if result.get("stopReason").and_then(Value::as_str) == Some("cancelled") {
                        (TerminalTurnStatus::Cancelled, None)
                    } else {
                        (TerminalTurnStatus::Completed, None)
                    }
                }
                Ok(Err(err)) => (TerminalTurnStatus::Failed, Some(err.to_string())),
                Err(_) => (
                    TerminalTurnStatus::Failed,
                    Some("ACP transport closed".into()),
                ),
            };

            let became_idle = {
                let mut tracker = prompts_bg.lock().unwrap_or_else(|e| e.into_inner());
                let removed = tracker.active.remove(&req_id);
                removed && !tracker.is_busy()
            };

            if let Some(hub) = hub_bg {
                let _ = hub.append_event(
                    &sid_bg,
                    TerminalActivityEvent::TurnFinished {
                        seq: 0,
                        ts: String::new(),
                        turn_id: turn_id_bg,
                        status,
                        error,
                        duration_ms: Some(duration_ms),
                    },
                );
            }

            if became_idle {
                invoke_activity(&activity_bg, &sid_bg);
            }
        });

        Ok(DeliveryReceipt {
            submission_id: turn_id,
            method: SubmissionMethod::Prompt,
            raw: Value::Null,
        })
    }

    async fn close(&self) {
        self.rpc.close().await;
    }
}

/// Shared ACP JSON-RPC 2.0 adapter parameterized by `AcpDialect` (`AntigravityDialect` / `GrokDialect`).
///
/// Each hosted session runs inside an isolated `ManagedAcpSession` subprocess; `list_sessions`
/// uses a short-lived metadata RPC process closed immediately after the call returns.
pub struct AcpRuntimeAdapter<D: AcpDialect> {
    dialect: D,
    config: AcpLaunchConfig,
    workers: StdMutex<HashMap<String, Arc<ManagedAcpSession>>>,
    session_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    model_cache: Mutex<Option<CachedModels>>,
    on_notification: Option<AcpNotificationHandler>,
    activity_cb: Arc<RwLock<Option<SessionActivityCallback>>>,
    terminal_hub: Option<TerminalHub>,
    allow_busy_prompt: bool,
}

impl<D: AcpDialect + 'static> AcpRuntimeAdapter<D> {
    pub fn new(dialect: D, config: AcpLaunchConfig) -> Self {
        let allow_busy_prompt = dialect.runtime() != RuntimeKind::Grok;
        Self {
            dialect,
            config,
            workers: StdMutex::new(HashMap::new()),
            session_locks: Mutex::new(HashMap::new()),
            model_cache: Mutex::new(None),
            on_notification: None,
            activity_cb: Arc::new(RwLock::new(None)),
            terminal_hub: None,
            allow_busy_prompt,
        }
    }

    pub fn with_notification_handler(mut self, handler: AcpNotificationHandler) -> Self {
        self.on_notification = Some(handler);
        self
    }

    pub fn with_terminal_hub(mut self, hub: TerminalHub) -> Self {
        self.terminal_hub = Some(hub);
        self
    }

    pub fn with_activity_callback(self, callback: SessionActivityCallback) -> Self {
        self.set_activity_callback(Some(callback));
        self
    }

    pub fn set_activity_callback(&self, callback: Option<SessionActivityCallback>) {
        if let Ok(mut guard) = self.activity_cb.write() {
            *guard = callback;
        }
    }

    fn notify_activity(&self, session_id: &str) {
        invoke_activity(&self.activity_cb, session_id);
    }

    async fn session_open_lock(&self, session_id: &str) -> Arc<Mutex<()>> {
        let mut map = self.session_locks.lock().await;
        Arc::clone(
            map.entry(session_id.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    fn get_live_worker(&self, session_id: &str) -> Option<Arc<ManagedAcpSession>> {
        let mut map = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        let existing = map.get(session_id).cloned()?;
        if existing.is_alive() {
            Some(existing)
        } else {
            map.remove(session_id);
            None
        }
    }

    async fn spawn_initialized_rpc(
        &self,
        command: &[String],
        on_notification: Option<AcpNotificationHandler>,
        on_close: Option<AcpCloseHandler>,
    ) -> RuntimeResult<Arc<AcpRpcClient>> {
        let mut env: BTreeMap<String, String> = self.dialect.child_env_defaults();
        env.extend(https_proxy_overrides(&self.config.https_proxy));
        let env_opt = (!env.is_empty()).then_some(&env);

        let client = Arc::new(
            AcpRpcClient::spawn_with_close(
                command,
                self.dialect.display_name(),
                self.config.timeout,
                env_opt,
                on_notification,
                on_close,
            )
            .await?,
        );
        if let Err(err) = client
            .call(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientInfo": { "name": "conflua", "version": VERSION },
                    "clientCapabilities": {}
                }),
            )
            .await
        {
            client.close().await;
            return Err(err);
        }
        Ok(client)
    }

    async fn ensure_worker(
        &self,
        session_id: &str,
        cwd: &str,
    ) -> RuntimeResult<Arc<ManagedAcpSession>> {
        if let Some(worker) = self.get_live_worker(session_id) {
            return Ok(worker);
        }
        let lock = self.session_open_lock(session_id).await;
        let _guard = lock.lock().await;
        if let Some(worker) = self.get_live_worker(session_id) {
            return Ok(worker);
        }

        let launch_cmd = self
            .dialect
            .transform_worker_command(&self.config.command, &self.config.permission)?;
        let close_activity = Arc::clone(&self.activity_cb);
        let close_sid = session_id.to_string();
        let on_close: AcpCloseHandler = Arc::new(move || {
            invoke_activity(&close_activity, &close_sid);
        });
        let rpc = self
            .spawn_initialized_rpc(&launch_cmd, self.on_notification.clone(), Some(on_close))
            .await?;

        let mcp = build_conflua_mcp_server(
            &self.config.cli_executable,
            session_id,
            &self.config.conflua_url,
        );
        let params =
            self.dialect
                .build_resume_params(session_id, cwd, &mcp, CONFLUA_SYSTEM_PROMPT_APPEND);
        let resume_res = match rpc.call("session/resume", params).await {
            Ok(res) => res,
            Err(err) => {
                rpc.close().await;
                return Err(err);
            }
        };
        let state = self.dialect.parse_open_state(&Value::Null, &resume_res);
        if !state.available_models.is_empty() {
            let models: Vec<ModelInfo> = state
                .available_models
                .iter()
                .cloned()
                .map(ModelInfo::from)
                .collect();
            *self.model_cache.lock().await = Some(CachedModels {
                fetched_at: Instant::now(),
                models,
            });
        }

        let worker = Arc::new(ManagedAcpSession {
            session_id: session_id.to_string(),
            cwd: cwd.to_string(),
            runtime: self.dialect.runtime(),
            allow_busy: self.allow_busy_prompt,
            rpc,
            state: StdMutex::new(state),
            prompts: Arc::new(StdMutex::new(PromptTracker::default())),
            activity_cb: Arc::clone(&self.activity_cb),
            terminal_hub: self.terminal_hub.clone(),
        });

        let previous = self
            .workers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session_id.to_string(), Arc::clone(&worker));
        if let Some(prev) = previous {
            prev.close().await;
        }
        self.notify_activity(session_id);
        Ok(worker)
    }

    pub fn session_presence(&self, session_id: &str) -> (SessionStatus, String) {
        let rt = self.dialect.runtime();
        let status = self
            .get_live_worker(session_id)
            .map(|w| w.status())
            .unwrap_or(SessionStatus::Unavailable);
        (status, activity_label(rt, status))
    }

    pub async fn open_session(&self, session_id: &str, cwd: &str) -> RuntimeResult<AcpOpenState> {
        let worker = self.ensure_worker(session_id, cwd).await?;
        Ok(worker.open_state())
    }

    pub async fn session_model_state(
        &self,
        session_id: &str,
        cwd: Option<&str>,
    ) -> RuntimeResult<(Option<String>, Option<String>, Vec<ModelInfo>)> {
        let worker = match self.get_live_worker(session_id) {
            Some(w) => w,
            None => {
                let resolved_cwd = cwd.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(".");
                self.ensure_worker(session_id, resolved_cwd).await?
            }
        };
        let state = worker.open_state();
        let mut models: Vec<ModelInfo> = state
            .available_models
            .into_iter()
            .map(ModelInfo::from)
            .collect();
        if models.is_empty() {
            models = self.list_models(None).await?;
        }
        Ok((
            state.current_model_id,
            state.current_reasoning_effort,
            models,
        ))
    }

    pub async fn update_session_model_state(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<(Option<String>, Option<String>, Vec<ModelInfo>)> {
        let worker = match self.get_live_worker(session_id) {
            Some(w) => w,
            None => {
                let resolved_cwd = cwd.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(".");
                self.ensure_worker(session_id, resolved_cwd).await?
            }
        };
        let current = worker.open_state();
        let updated = self
            .dialect
            .apply_model_and_effort(&worker.rpc, session_id, current, model, reasoning_effort)
            .await?;
        worker.set_open_state(updated.clone());
        let mut models: Vec<ModelInfo> = updated
            .available_models
            .into_iter()
            .map(ModelInfo::from)
            .collect();
        if models.is_empty() {
            models = self.list_models(None).await?;
        }
        Ok((
            updated.current_model_id,
            updated.current_reasoning_effort,
            models,
        ))
    }

    fn state_to_session_info(&self, session_id: &str, state: &AcpOpenState) -> SessionInfo {
        let live_status = self
            .get_live_worker(session_id)
            .map(|w| w.status())
            .unwrap_or(SessionStatus::Idle);
        let cwd = self.get_live_worker(session_id).map(|w| w.cwd.clone());
        SessionInfo {
            id: session_id.to_string(),
            runtime: self.dialect.runtime(),
            provider: self.dialect.runtime().as_str().to_string(),
            name: session_id.to_string(),
            status: live_status,
            archived: false,
            model: state.current_model_id.clone(),
            reasoning_effort: state.current_reasoning_effort.clone(),
            cwd,
            updated_at: None,
            extra: Value::Null,
        }
    }
}

impl<D: AcpDialect + 'static> AgentRuntimeAdapter for AcpRuntimeAdapter<D> {
    fn runtime(&self) -> RuntimeKind {
        self.dialect.runtime()
    }

    fn list_sessions<'a>(
        &'a self,
        workspace_path: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<SessionInfo>>> {
        Box::pin(async move {
            // Short-lived metadata RPC process; always closed immediately after session/list.
            let rpc = self
                .spawn_initialized_rpc(&self.config.command, None, None)
                .await?;
            let mut params = json!({});
            if let Some(cwd) = workspace_path {
                params["cwd"] = Value::String(cwd.to_string());
            }
            let resp_res = rpc.call("session/list", params).await;
            rpc.close().await;
            let resp = resp_res?;

            let mut out = Vec::new();
            if let Some(items) = resp.get("sessions").and_then(Value::as_array) {
                for item in items {
                    let Some(id) = item
                        .get("sessionId")
                        .or_else(|| item.get("id"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let title = item
                        .get("title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(id);
                    let live_status = self
                        .get_live_worker(id)
                        .map(|w| w.status())
                        .unwrap_or(SessionStatus::Idle);
                    out.push(SessionInfo {
                        id: id.to_string(),
                        runtime: self.dialect.runtime(),
                        provider: self.dialect.runtime().as_str().to_string(),
                        name: title.to_string(),
                        status: live_status,
                        archived: false,
                        model: item
                            .get("model")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        reasoning_effort: item
                            .get("reasoningEffort")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        cwd: item
                            .get("cwd")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        updated_at: item
                            .get("updatedAt")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        extra: item.clone(),
                    });
                }
            }
            Ok(out)
        })
    }

    fn list_models<'a>(
        &'a self,
        session_id: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<ModelInfo>>> {
        Box::pin(async move {
            if let Some(sid) = session_id {
                if let Some(worker) = self.get_live_worker(sid) {
                    let models: Vec<ModelInfo> = worker
                        .open_state()
                        .available_models
                        .into_iter()
                        .map(ModelInfo::from)
                        .collect();
                    if !models.is_empty() {
                        *self.model_cache.lock().await = Some(CachedModels {
                            fetched_at: Instant::now(),
                            models: models.clone(),
                        });
                        return Ok(models);
                    }
                }
            }
            if let Some(cached) = self.model_cache.lock().await.as_ref() {
                if cached.fetched_at.elapsed() < self.config.model_cache_ttl {
                    return Ok(cached.models.clone());
                }
            }
            {
                let live_models: Option<Vec<ModelInfo>> = {
                    let map = self.workers.lock().unwrap_or_else(|e| e.into_inner());
                    map.values().filter(|w| w.is_alive()).find_map(|w| {
                        let st = w.open_state();
                        (!st.available_models.is_empty()).then(|| {
                            st.available_models
                                .into_iter()
                                .map(ModelInfo::from)
                                .collect()
                        })
                    })
                };
                if let Some(models) = live_models {
                    *self.model_cache.lock().await = Some(CachedModels {
                        fetched_at: Instant::now(),
                        models: models.clone(),
                    });
                    return Ok(models);
                }
            }
            let proxy_env = https_proxy_overrides(&self.config.https_proxy);
            let env_opt = (!proxy_env.is_empty()).then_some(&proxy_env);
            let parsed = self
                .dialect
                .load_cli_models(&self.config.command, self.config.timeout, env_opt)
                .await?;
            let models: Vec<ModelInfo> = parsed.into_iter().map(ModelInfo::from).collect();
            *self.model_cache.lock().await = Some(CachedModels {
                fetched_at: Instant::now(),
                models: models.clone(),
            });
            Ok(models)
        })
    }

    fn deliver<'a>(
        &'a self,
        request: &'a DeliveryRequest,
    ) -> BoxFuture<'a, RuntimeResult<DeliveryReceipt>> {
        Box::pin(async move {
            let worker = self
                .ensure_worker(&request.target_session_id, &request.workspace_path)
                .await?;
            worker.submit_prompt(request.render_text()).await
        })
    }

    fn interrupt<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<InterruptResult>> {
        Box::pin(async move {
            let Some(worker) = self.get_live_worker(session_id) else {
                return Ok(InterruptResult {
                    session_id: session_id.to_string(),
                    interrupted: false,
                    detail: None,
                });
            };
            if !worker.is_busy() {
                return Ok(InterruptResult {
                    session_id: session_id.to_string(),
                    interrupted: false,
                    detail: None,
                });
            }
            let turn_id = worker
                .last_active_prompt_id()
                .map(|req_id| format!("acp-{req_id}"));
            worker
                .rpc
                .notify("session/cancel", json!({ "sessionId": session_id }))
                .await?;
            Ok(InterruptResult {
                session_id: session_id.to_string(),
                interrupted: true,
                detail: turn_id,
            })
        })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<SessionInfo>> {
        Box::pin(async move {
            let worker = match self.get_live_worker(session_id) {
                Some(w) => w,
                None => self.ensure_worker(session_id, ".").await?,
            };
            let current = worker.open_state();
            let updated = self
                .dialect
                .apply_model_and_effort(&worker.rpc, session_id, current, model, reasoning_effort)
                .await?;
            worker.set_open_state(updated.clone());
            Ok(self.state_to_session_info(session_id, &updated))
        })
    }

    fn close_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, RuntimeResult<()>> {
        Box::pin(async move {
            let removed = self
                .workers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(session_id);
            if let Some(worker) = removed {
                worker.close().await;
            }
            self.notify_activity(session_id);
            Ok(())
        })
    }

    fn shutdown<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let all_workers: Vec<Arc<ManagedAcpSession>> = self
                .workers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .drain()
                .map(|(_, w)| w)
                .collect();
            for worker in all_workers {
                worker.close().await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::antigravity::AntigravityDialect;
    use crate::acp::grok::GrokDialect;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::tempdir;

    fn make_req(sid: &str, seq: i64, content: &str) -> DeliveryRequest {
        DeliveryRequest {
            delivery_id: format!("d-{sid}-{seq}"),
            channel_id: "c1".into(),
            message_seq: seq,
            sender: "u".into(),
            recipient: "a".into(),
            target_session_id: sid.into(),
            client_message_id: format!("cm-{sid}-{seq}"),
            workspace_path: "/tmp".into(),
            content: content.into(),
            refer_message_seq: None,
            capabilities: vec![],
            steer_if_active: false,
        }
    }

    fn write_stub_acp(dir: &std::path::Path) -> String {
        let script = dir.join("stub_acp.py");
        let body = r#"import json, os, sys, threading, time
thought_key = "reasoning_effort" if "--always-approve" in sys.argv else "thought_level"
write_lock = threading.Lock()
pending_prompts = {}
pending_lock = threading.Lock()

def send(obj):
    line = json.dumps(obj) + "\n"
    with write_lock:
        sys.stdout.write(line)
        sys.stdout.flush()

def handle_delayed_prompt(req_id, delay):
    time.sleep(delay)
    send({"jsonrpc": "2.0", "id": req_id, "result": {"turnId": f"t-{req_id}", "pid": os.getpid()}})

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        with write_lock:
            sys.stdout.write("NOISY LOG LINE\n")
            sys.stdout.flush()
        send({"jsonrpc":"2.0","id":req_id,"result":{"protocolVersion":1,"unknown":True,"pid":os.getpid()}})
    elif method == "session/list":
        send({"jsonrpc":"2.0","id":req_id,"result":{"sessions":[{"sessionId":"s-1","title":"Demo","cwd":"/tmp","extra":1}]}})
    elif method == "session/resume":
        send({"jsonrpc":"2.0","id":req_id,"result":{"pid":os.getpid(),"configOptions":[{"id":"model","currentValue":"m-a","options":[{"value":"m-a","name":"Model A"},{"value":"m-b","name":"Model B"}]},{"id":thought_key,"currentValue":"medium","options":[{"value":"low"},{"value":"medium"},{"value":"high"}]}]}})
    elif method == "session/set_config_option":
        cid = params.get("configId")
        val = params.get("value")
        send({"jsonrpc":"2.0","id":req_id,"result":{"configOptions":[{"id":"model","currentValue":val if cid=="model" else "m-a","options":[{"value":"m-a"},{"value":"m-b"}]},{"id":thought_key,"currentValue":val if cid==thought_key else "medium","options":[{"value":"low"},{"value":"medium"},{"value":"high"}]}]}})
    elif method == "session/prompt":
        prompt_text = ((params.get("prompt") or [{}])[0]).get("text", "")
        if "HANG_UNTIL_CANCEL" in prompt_text:
            sid = params.get("sessionId")
            with pending_lock:
                pending_prompts.setdefault(sid, []).append(req_id)
        elif "SLOW_PROMPT" in prompt_text:
            threading.Thread(target=handle_delayed_prompt, args=(req_id, 1.2), daemon=True).start()
        else:
            send({"jsonrpc":"2.0","id":req_id,"result":{"turnId":"t-42","pid":os.getpid()}})
    elif method == "session/cancel":
        sid = params.get("sessionId")
        with pending_lock:
            waiting = pending_prompts.pop(sid, [])
        for wid in waiting:
            send({"jsonrpc":"2.0","id":wid,"result":{"stopReason":"cancelled"}})
    else:
        send({"jsonrpc":"2.0","id":req_id,"result":{}})
"#;
        fs::write(&script, body).unwrap();
        script.display().to_string()
    }

    #[tokio::test]
    async fn antigravity_and_grok_dialects_work_over_stub_acp() {
        let dir = tempdir().unwrap();
        let script = write_stub_acp(dir.path());

        let agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script.clone()],
                "http://127.0.0.1:9081",
            ),
        );
        let sessions = agy.list_sessions(Some("/tmp")).await.unwrap();
        assert_eq!(sessions[0].id, "s-1");

        let receipt = agy.deliver(&make_req("s-1", 1, "hello")).await.unwrap();
        assert_eq!(receipt.method, SubmissionMethod::Prompt);
        assert!(
            receipt.submission_id.starts_with("acp-"),
            "expected acp-<req_id>, got {}",
            receipt.submission_id
        );

        let models = agy.list_models(Some("s-1")).await.unwrap();
        assert_eq!(models.len(), 2);

        let updated = agy
            .update_session_model("s-1", Some("m-b"), Some("high"))
            .await
            .unwrap();
        assert_eq!(updated.model.as_deref(), Some("m-b"));
        assert_eq!(updated.reasoning_effort.as_deref(), Some("high"));

        let bad_effort = agy
            .update_session_model("s-1", None, Some("bogus"))
            .await
            .unwrap_err();
        assert!(matches!(
            bad_effort,
            RuntimeError::RpcRejected { code: -32602, .. }
        ));
        agy.interrupt("s-1").await.unwrap();
        agy.shutdown().await;

        let grok = AcpRuntimeAdapter::new(
            GrokDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script, "agent".into()],
                "http://127.0.0.1:9081",
            ),
        );
        let g_state = grok.open_session("s-1", "/tmp").await.unwrap();
        assert_eq!(g_state.current_model_id.as_deref(), Some("m-a"));
        assert_eq!(g_state.current_reasoning_effort.as_deref(), Some("medium"));
        let g_upd = grok
            .update_session_model("s-1", Some("m-b"), Some("high"))
            .await
            .unwrap();
        assert_eq!(g_upd.reasoning_effort.as_deref(), Some("high"));
        grok.shutdown().await;
    }

    #[tokio::test]
    async fn slow_prompt_returns_immediately_and_finishes_in_background_beyond_timeout() {
        let dir = tempdir().unwrap();
        let script = write_stub_acp(dir.path());
        let hub = TerminalHub::default();
        let activity_hits = Arc::new(AtomicUsize::new(0));
        let hits_cb = Arc::clone(&activity_hits);

        let mut cfg = AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081");
        cfg.timeout = Duration::from_millis(200);
        let agy = AcpRuntimeAdapter::new(AntigravityDialect, cfg)
            .with_terminal_hub(hub.clone())
            .with_activity_callback(Arc::new(move |_| {
                hits_cb.fetch_add(1, Ordering::SeqCst);
            }));

        // Warm session so we measure pure deliver() latency.
        agy.open_session("s-slow", "/tmp").await.unwrap();
        let start = Instant::now();
        let receipt = agy
            .deliver(&make_req("s-slow", 1, "SLOW_PROMPT"))
            .await
            .unwrap();
        let elapsed = start.elapsed();

        assert!(receipt.submission_id.starts_with("acp-"));
        assert!(
            elapsed < Duration::from_millis(200),
            "deliver must return immediately without waiting for prompt, took {elapsed:?}"
        );
        assert_eq!(agy.session_presence("s-slow").0, SessionStatus::Active);

        // Wait for the 1.2s slow prompt to complete in the background (> 6x config.timeout).
        let mut finished = false;
        for _ in 0..40 {
            if agy.session_presence("s-slow").0 == SessionStatus::Idle {
                finished = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(finished, "slow prompt should complete and return to Idle");
        assert!(activity_hits.load(Ordering::SeqCst) >= 2);

        let sub = hub.subscribe_events("s-slow").unwrap();
        assert!(sub.initial_events.iter().any(|ev| matches!(
            ev,
            TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Completed,
                duration_ms: Some(ms),
                ..
            } if turn_id == &receipt.submission_id && *ms >= 900
        )));
        agy.shutdown().await;
    }

    #[tokio::test]
    async fn hanging_prompt_cancel_emits_turn_finished_cancelled_and_restores_idle() {
        let dir = tempdir().unwrap();
        let script = write_stub_acp(dir.path());
        let hub = TerminalHub::default();

        let agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
        )
        .with_terminal_hub(hub.clone());

        let receipt = agy
            .deliver(&make_req("s-cancel", 1, "HANG_UNTIL_CANCEL"))
            .await
            .unwrap();
        assert_eq!(agy.session_presence("s-cancel").0, SessionStatus::Active);

        let intr = agy.interrupt("s-cancel").await.unwrap();
        assert!(intr.interrupted);
        assert_eq!(intr.detail.as_deref(), Some(receipt.submission_id.as_str()));

        let mut became_idle = false;
        for _ in 0..30 {
            if agy.session_presence("s-cancel").0 == SessionStatus::Idle {
                became_idle = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(became_idle, "cancelled prompt must restore Idle state");

        let idle_intr = agy.interrupt("s-cancel").await.unwrap();
        assert!(!idle_intr.interrupted);
        assert!(idle_intr.detail.is_none());

        let sub = hub.subscribe_events("s-cancel").unwrap();
        assert!(sub.initial_events.iter().any(|ev| matches!(
            ev,
            TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Cancelled,
                ..
            } if turn_id == &receipt.submission_id
        )));
        agy.shutdown().await;
    }

    #[tokio::test]
    async fn concurrent_sessions_are_isolated_closing_one_keeps_other_alive() {
        let dir = tempdir().unwrap();
        let script = write_stub_acp(dir.path());
        let agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
        );

        agy.open_session("s-a", "/tmp").await.unwrap();
        agy.open_session("s-b", "/tmp").await.unwrap();
        assert_eq!(agy.session_presence("s-a").0, SessionStatus::Idle);
        assert_eq!(agy.session_presence("s-b").0, SessionStatus::Idle);

        agy.close_session("s-a").await.unwrap();
        assert_eq!(agy.session_presence("s-a").0, SessionStatus::Unavailable);
        assert_eq!(agy.session_presence("s-b").0, SessionStatus::Idle);

        let receipt = agy
            .deliver(&make_req("s-b", 2, "still alive"))
            .await
            .unwrap();
        assert!(receipt.submission_id.starts_with("acp-"));
        agy.shutdown().await;
    }

    #[tokio::test]
    async fn grok_defers_second_delivery_while_prompt_is_active() {
        let dir = tempdir().unwrap();
        let script = write_stub_acp(dir.path());
        let grok = AcpRuntimeAdapter::new(
            GrokDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script, "agent".into()],
                "http://127.0.0.1:9081",
            ),
        );

        let first = grok
            .deliver(&make_req("s-grok", 1, "HANG_UNTIL_CANCEL"))
            .await
            .unwrap();
        assert!(first.submission_id.starts_with("acp-"));
        assert_eq!(grok.session_presence("s-grok").0, SessionStatus::Active);

        let second_err = grok
            .deliver(&make_req("s-grok", 2, "queued follow-up"))
            .await
            .unwrap_err();
        assert!(
            matches!(second_err, RuntimeError::DeliveryDeferred { ref runtime, .. } if runtime == "grok"),
            "expected DeliveryDeferred for grok while busy, got {second_err:?}"
        );

        grok.interrupt("s-grok").await.unwrap();
        let mut became_idle = false;
        for _ in 0..30 {
            if grok.session_presence("s-grok").0 == SessionStatus::Idle {
                became_idle = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(became_idle);
        grok.shutdown().await;
    }

    #[test]
    fn grok_cli_models_and_auth_error_detection() {
        let out = "Header\nAvailable models:\n  - grok-4 (default)\n  * grok-3-mini\n";
        let models = GrokDialect::parse_cli_models_output(out).unwrap();
        assert_eq!(models, vec!["grok-4", "grok-3-mini"]);
        assert!(GrokDialect::is_auth_failure_output(
            "401 Unauthorized: invalid API key"
        ));
        assert!(!GrokDialect::is_auth_failure_output("network timeout"));
    }
}
