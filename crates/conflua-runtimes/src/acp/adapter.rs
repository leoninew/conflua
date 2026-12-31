use std::collections::{BTreeMap, HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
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

/// Unified ACP terminal activity event callback: `(session_id, event_payload)`.
///
/// `event_payload` carries `kind: "prompt_submitted" | "session_update" | "prompt_finished"`
/// matching `crate::acp::terminal::AcpEventNormalizer::normalize_event`.
pub type AcpTerminalEventHandler = Arc<dyn Fn(&str, &Value) + Send + Sync>;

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

const ACP_SESSION_LIST_CACHE_TTL: Duration = Duration::from_secs(4);
const MAX_ACP_SESSION_LIST_CACHE_ENTRIES: usize = 64;

struct CachedModels {
    fetched_at: Instant,
    models: Vec<ModelInfo>,
}

struct CachedSessionList {
    fetched_at: Instant,
    sessions: Vec<SessionInfo>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct AcpCommandOption {
    name: String,
    description: String,
}

fn parse_available_commands(raw: Option<&Value>) -> Vec<AcpCommandOption> {
    let Some(items) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !seen.insert(name.to_string()) {
            continue;
        }
        let description = obj
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        out.push(AcpCommandOption {
            name: name.to_string(),
            description,
        });
    }
    out
}

fn invoke_activity(slot: &RwLock<Option<SessionActivityCallback>>, session_id: &str) {
    let cb = slot.read().ok().and_then(|g| g.clone());
    if let Some(callback) = cb {
        callback(session_id);
    }
}

fn has_terminal_event_handler(slot: &RwLock<Option<AcpTerminalEventHandler>>) -> bool {
    slot.read().ok().is_some_and(|g| g.is_some())
}

fn invoke_terminal_event(
    slot: &RwLock<Option<AcpTerminalEventHandler>>,
    session_id: &str,
    payload: &Value,
) {
    let cb = slot.read().ok().and_then(|g| g.clone());
    if let Some(callback) = cb {
        if catch_unwind(AssertUnwindSafe(|| callback(session_id, payload))).is_err() {
            tracing::warn!(
                session_id = %session_id,
                "ACP terminal event handler panicked; isolating error"
            );
        }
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
    name: Arc<StdMutex<String>>,
    #[allow(dead_code)]
    available_commands: Arc<StdMutex<Vec<AcpCommandOption>>>,
    prompts: Arc<StdMutex<PromptTracker>>,
    next_turn_seq: AtomicU64,
    activity_cb: Arc<RwLock<Option<SessionActivityCallback>>>,
    terminal_event_cb: Arc<RwLock<Option<AcpTerminalEventHandler>>>,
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

    fn snapshot(&self) -> SessionInfo {
        let state = self.open_state();
        let name = self.name.lock().unwrap_or_else(|e| e.into_inner()).clone();
        SessionInfo {
            id: self.session_id.clone(),
            runtime: self.runtime,
            provider: self.runtime.as_str().to_string(),
            name,
            status: self.status(),
            archived: false,
            model: state.current_model_id,
            reasoning_effort: state.current_reasoning_effort,
            cwd: Some(self.cwd.clone()),
            updated_at: None,
            extra: Value::Null,
        }
    }

    async fn submit_prompt(
        &self,
        text: String,
        images: &[crate::traits::DeliveryImage],
    ) -> RuntimeResult<DeliveryReceipt> {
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
        let mut block_items = vec![json!({ "type": "text", "text": text })];
        let mut has_images = false;
        for image in images {
            if let Some(encoded) = crate::traits::read_image_base64_async(&image.path).await {
                has_images = true;
                block_items.push(json!({
                    "type": "image",
                    "mimeType": image.media_type,
                    "data": encoded,
                }));
            }
        }
        let prompt_blocks = Value::Array(block_items);
        let prompt_turn_id = if has_terminal_event_handler(&self.terminal_event_cb) {
            let seq = self.next_turn_seq.fetch_add(1, Ordering::SeqCst);
            let tid = format!("acp-turn-{seq}");
            // Emit prompt_submitted BEFORE send_request so session/update notifications
            // can never race ahead of TurnStarted and create an implicit turn.
            invoke_terminal_event(
                &self.terminal_event_cb,
                &self.session_id,
                &json!({
                    "kind": "prompt_submitted",
                    "turnId": tid,
                    "prompt": prompt_blocks,
                }),
            );
            Some(tid)
        } else {
            None
        };

        let send_res = self
            .rpc
            .send_request(
                "session/prompt",
                json!({
                    "sessionId": self.session_id,
                    "prompt": prompt_blocks,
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
                if let Some(ref tid) = prompt_turn_id {
                    let duration_ms = started.elapsed().as_millis() as i64;
                    invoke_terminal_event(
                        &self.terminal_event_cb,
                        &self.session_id,
                        &json!({
                            "kind": "prompt_finished",
                            "turnId": tid,
                            "status": "failed",
                            "error": err.to_string(),
                            "durationMs": duration_ms,
                        }),
                    );
                }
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

        let submission_id = format!("acp-{req_id}");
        if prompt_turn_id.is_none() {
            if let Some(ref hub) = self.terminal_hub {
                let _ = hub.append_event(
                    &self.session_id,
                    TerminalActivityEvent::TurnStarted {
                        seq: 0,
                        ts: String::new(),
                        turn_id: submission_id.clone(),
                        prompt: Some(text),
                        has_images: has_images.then_some(true),
                    },
                );
            }
        }

        let prompts_bg = Arc::clone(&self.prompts);
        let activity_bg = Arc::clone(&self.activity_cb);
        let terminal_bg = Arc::clone(&self.terminal_event_cb);
        let hub_bg = self.terminal_hub.clone();
        let sid_bg = self.session_id.clone();
        let legacy_turn_id = submission_id.clone();
        tokio::spawn(async move {
            // Intentionally await without a 30s timeout: ACP agent turns may run arbitrarily long.
            let outcome = rx.await;
            let duration_ms = started.elapsed().as_millis() as i64;
            let (status, stop_reason, error) = match outcome {
                Ok(Ok(result)) => {
                    let reason = result
                        .get("stopReason")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    let is_cancelled = reason.as_deref().is_some_and(|r| {
                        matches!(
                            r.trim().to_ascii_lowercase().as_str(),
                            "cancelled" | "canceled" | "interrupted" | "aborted"
                        )
                    });
                    if is_cancelled {
                        (TerminalTurnStatus::Cancelled, reason, None)
                    } else {
                        (TerminalTurnStatus::Completed, reason, None)
                    }
                }
                Ok(Err(err)) => (TerminalTurnStatus::Failed, None, Some(err.to_string())),
                Err(_) => (
                    TerminalTurnStatus::Failed,
                    None,
                    Some("ACP transport closed".into()),
                ),
            };

            let became_idle = {
                let mut tracker = prompts_bg.lock().unwrap_or_else(|e| e.into_inner());
                let removed = tracker.active.remove(&req_id);
                removed && !tracker.is_busy()
            };

            let emit_handler_tid = prompt_turn_id.or_else(|| {
                has_terminal_event_handler(&terminal_bg).then(|| legacy_turn_id.clone())
            });
            if let Some(tid) = emit_handler_tid {
                let status_str = match status {
                    TerminalTurnStatus::Completed => "completed",
                    TerminalTurnStatus::Cancelled => "cancelled",
                    TerminalTurnStatus::Failed => "failed",
                };
                let mut payload = json!({
                    "kind": "prompt_finished",
                    "turnId": tid,
                    "status": status_str,
                    "durationMs": duration_ms,
                });
                if let Some(reason) = stop_reason {
                    payload["stopReason"] = Value::String(reason);
                }
                if let Some(err_msg) = error {
                    payload["error"] = Value::String(err_msg);
                }
                invoke_terminal_event(&terminal_bg, &sid_bg, &payload);
            } else if let Some(hub) = hub_bg {
                let _ = hub.append_event(
                    &sid_bg,
                    TerminalActivityEvent::TurnFinished {
                        seq: 0,
                        ts: String::new(),
                        turn_id: legacy_turn_id,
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
            submission_id,
            method: SubmissionMethod::Prompt,
            raw: Value::Null,
        })
    }

    async fn close(&self, close_remote: bool, close_timeout: Duration) {
        if close_remote && !self.rpc.is_closed() {
            let _ = self
                .rpc
                .call_with_timeout(
                    "session/close",
                    json!({ "sessionId": self.session_id }),
                    close_timeout,
                )
                .await;
        }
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
    session_list_cache: StdMutex<HashMap<Option<String>, CachedSessionList>>,
    session_list_locks: StdMutex<HashMap<Option<String>, Arc<Mutex<()>>>>,
    model_cache: Mutex<Option<CachedModels>>,
    model_refresh_lock: Mutex<()>,
    on_notification: Option<AcpNotificationHandler>,
    activity_cb: Arc<RwLock<Option<SessionActivityCallback>>>,
    terminal_event_cb: Arc<RwLock<Option<AcpTerminalEventHandler>>>,
    terminal_hub: Option<TerminalHub>,
    allow_busy_prompt: bool,
    effort_resolver: Option<crate::traits::ModelEffortResolver>,
}

impl<D: AcpDialect + 'static> AcpRuntimeAdapter<D> {
    pub fn new(dialect: D, config: AcpLaunchConfig) -> Self {
        let allow_busy_prompt = dialect.runtime() != RuntimeKind::Grok;
        Self {
            dialect,
            config,
            workers: StdMutex::new(HashMap::new()),
            session_locks: Mutex::new(HashMap::new()),
            session_list_cache: StdMutex::new(HashMap::new()),
            session_list_locks: StdMutex::new(HashMap::new()),
            model_cache: Mutex::new(None),
            model_refresh_lock: Mutex::new(()),
            on_notification: None,
            activity_cb: Arc::new(RwLock::new(None)),
            terminal_event_cb: Arc::new(RwLock::new(None)),
            terminal_hub: None,
            allow_busy_prompt,
            effort_resolver: None,
        }
    }

    pub fn with_effort_resolver(mut self, resolver: crate::traits::ModelEffortResolver) -> Self {
        self.effort_resolver = Some(resolver);
        self
    }

    pub fn with_notification_handler(mut self, handler: AcpNotificationHandler) -> Self {
        self.on_notification = Some(handler);
        self
    }

    pub fn with_terminal_hub(mut self, hub: TerminalHub) -> Self {
        self.terminal_hub = Some(hub);
        self
    }

    pub fn with_terminal_event_handler(self, handler: AcpTerminalEventHandler) -> Self {
        self.set_terminal_event_handler(Some(handler));
        self
    }

    pub fn set_terminal_event_handler(&self, handler: Option<AcpTerminalEventHandler>) {
        if let Ok(mut guard) = self.terminal_event_cb.write() {
            *guard = handler;
        }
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
        let key = if map.contains_key(session_id) {
            session_id.to_string()
        } else {
            map.keys()
                .find(|k| k.eq_ignore_ascii_case(session_id))
                .cloned()?
        };
        let existing = map.get(&key).cloned()?;
        if existing.is_alive() {
            Some(existing)
        } else {
            map.remove(&key);
            None
        }
    }

    /// Return a live worker snapshot directly without spawning an external ACP subprocess.
    pub fn live_session_snapshot(&self, session_id: &str) -> Option<SessionInfo> {
        self.get_live_worker(session_id).map(|w| w.snapshot())
    }

    fn invalidate_session_list_cache(&self) {
        if let Ok(mut cache) = self.session_list_cache.lock() {
            cache.clear();
        }
    }

    fn session_list_lock_for(&self, key: &Option<String>) -> Arc<Mutex<()>> {
        let mut map = self
            .session_list_locks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_ACP_SESSION_LIST_CACHE_ENTRIES && !map.contains_key(key) {
            map.retain(|_, lock| Arc::strong_count(lock) > 1);
        }
        Arc::clone(
            map.entry(key.clone())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    fn overlay_live_worker_statuses(&self, mut sessions: Vec<SessionInfo>) -> Vec<SessionInfo> {
        for item in &mut sessions {
            if let Some(worker) = self.get_live_worker(&item.id) {
                item.status = worker.status();
                let open = worker.open_state();
                if open.current_model_id.is_some() {
                    item.model = open.current_model_id;
                }
                if open.current_reasoning_effort.is_some() {
                    item.reasoning_effort = open.current_reasoning_effort;
                }
            } else {
                item.status = SessionStatus::Offline;
            }
        }
        sessions
    }

    fn cached_session_list(&self, key: &Option<String>) -> Option<Vec<SessionInfo>> {
        let cached = self.session_list_cache.lock().ok().and_then(|map| {
            map.get(key)
                .filter(|entry| entry.fetched_at.elapsed() < ACP_SESSION_LIST_CACHE_TTL)
                .map(|entry| entry.sessions.clone())
        })?;
        Some(self.overlay_live_worker_statuses(cached))
    }

    fn close_timeout(&self) -> Duration {
        self.config.timeout.min(Duration::from_secs(5))
    }

    async fn spawn_initialized_rpc(
        &self,
        command: &[String],
        on_notification: Option<AcpNotificationHandler>,
        on_close: Option<AcpCloseHandler>,
    ) -> RuntimeResult<(Arc<AcpRpcClient>, Value)> {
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
        let init_result = match client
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
            Ok(res) => res,
            Err(err) => {
                client.close().await;
                return Err(err);
            }
        };
        Ok((client, init_result))
    }

    async fn allocate_session(&self, working_path: &str) -> RuntimeResult<String> {
        let (rpc, _init) = self
            .spawn_initialized_rpc(&self.config.command, None, None)
            .await?;
        let created = match rpc
            .call(
                "session/new",
                json!({
                    "cwd": working_path,
                    "mcpServers": [],
                }),
            )
            .await
        {
            Ok(res) => res,
            Err(err) => {
                rpc.close().await;
                return Err(err);
            }
        };
        let Some(raw_id) = created
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            rpc.close().await;
            return Err(RuntimeError::Disconnected {
                runtime: self.dialect.display_name().to_string(),
                message: format!(
                    "{} session/new did not return a sessionId",
                    self.dialect.display_name()
                ),
            });
        };
        let session_id = uuid::Uuid::parse_str(raw_id)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| raw_id.to_string());
        let close_res = rpc
            .call("session/close", json!({ "sessionId": session_id }))
            .await;
        rpc.close().await;
        close_res?;
        Ok(session_id)
    }

    async fn open_worker_locked(
        &self,
        session_id: &str,
        cwd: &str,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
        resume_effort_mode: bool,
    ) -> RuntimeResult<Arc<ManagedAcpSession>> {
        if self.config.conflua_url.trim().is_empty() {
            return Err(RuntimeError::Configuration {
                runtime: self.dialect.display_name().to_string(),
                message: "Conflua server URL is required to host ACP sessions".into(),
            });
        }
        let launch_cmd = self
            .dialect
            .transform_worker_command(&self.config.command, &self.config.permission)?;
        let worker_name = Arc::new(StdMutex::new("未命名会话".to_string()));
        let worker_commands: Arc<StdMutex<Vec<AcpCommandOption>>> =
            Arc::new(StdMutex::new(Vec::new()));
        let notif_sid = session_id.to_string();
        let notif_name = Arc::clone(&worker_name);
        let notif_commands = Arc::clone(&worker_commands);
        let notif_terminal = Arc::clone(&self.terminal_event_cb);
        let notif_user_cb = self.on_notification.clone();
        let on_notification: AcpNotificationHandler =
            Arc::new(move |method: &str, params: &Value| {
                if method == "session/update" {
                    if let Some(update) = params.get("update").and_then(Value::as_object) {
                        let param_sid = params
                            .get("sessionId")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let matches_session =
                            param_sid.is_none() || param_sid == Some(notif_sid.as_str());
                        if matches_session {
                            let payload = json!({
                                "kind": "session_update",
                                "sessionId": notif_sid,
                                "update": Value::Object(update.clone()),
                            });
                            invoke_terminal_event(&notif_terminal, &notif_sid, &payload);
                        }
                        if let Some(kind) = update.get("sessionUpdate").and_then(Value::as_str) {
                            if kind == "available_commands_update" {
                                let parsed =
                                    parse_available_commands(update.get("availableCommands"));
                                if let Ok(mut guard) = notif_commands.lock() {
                                    *guard = parsed;
                                }
                            } else if kind == "session_info_update" {
                                if let Some(raw_title) = update.get("title").and_then(Value::as_str)
                                {
                                    let normalized =
                                        raw_title.split_whitespace().collect::<Vec<_>>().join(" ");
                                    if !normalized.is_empty() {
                                        if let Ok(mut guard) = notif_name.lock() {
                                            *guard = normalized;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(ref user_cb) = notif_user_cb {
                    user_cb(method, params);
                }
            });

        let close_activity = Arc::clone(&self.activity_cb);
        let close_sid = session_id.to_string();
        let on_close: AcpCloseHandler = Arc::new(move || {
            invoke_activity(&close_activity, &close_sid);
        });
        let (rpc, init_result) = self
            .spawn_initialized_rpc(&launch_cmd, Some(on_notification), Some(on_close))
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
        let mut state = self.dialect.parse_open_state(&init_result, &resume_res);
        if let Some(mode) = self.dialect.session_mode(&self.config.permission) {
            if let Err(err) = self.dialect.apply_mode(&rpc, session_id, mode).await {
                rpc.close().await;
                return Err(err);
            }
        }
        let req_model = model.map(str::trim).filter(|s| !s.is_empty());
        let req_effort = reasoning_effort.map(str::trim).filter(|s| !s.is_empty());
        if resume_effort_mode {
            if req_effort.is_some() || self.effort_resolver.is_some() {
                let configured = self
                    .effort_resolver
                    .as_ref()
                    .and_then(|f| f(state.current_model_id.as_deref()));
                let target_effort = conflua_domain::preferences::resolve_resume_reasoning_effort(
                    req_effort,
                    configured.as_deref(),
                    &state.thought_levels,
                );
                if let Some(eff) = target_effort {
                    if state.current_reasoning_effort.as_deref() != Some(eff.as_str()) {
                        match self
                            .dialect
                            .apply_model_and_effort(
                                &rpc,
                                session_id,
                                state.clone(),
                                None,
                                Some(&eff),
                            )
                            .await
                        {
                            Ok(next) => state = next,
                            Err(err) => {
                                tracing::warn!(
                                    runtime = self.dialect.runtime().as_str(),
                                    session_id = %session_id,
                                    effort = %eff,
                                    error = %err,
                                    "failed to restore reasoning effort on ACP resume; continuing"
                                );
                            }
                        }
                    }
                }
            }
        } else {
            if req_model.is_some() || req_effort.is_some() {
                state = match self
                    .dialect
                    .apply_model_and_effort(&rpc, session_id, state, req_model, req_effort)
                    .await
                {
                    Ok(next) => next,
                    Err(err) => {
                        rpc.close().await;
                        return Err(err);
                    }
                };
            }
            if req_effort.is_none()
                && self.effort_resolver.is_some()
                && !state.thought_levels.is_empty()
            {
                let configured = self
                    .effort_resolver
                    .as_ref()
                    .and_then(|f| f(state.current_model_id.as_deref()));
                if let Some(eff) = conflua_domain::preferences::resolve_resume_reasoning_effort(
                    None,
                    configured.as_deref(),
                    &state.thought_levels,
                ) {
                    if state.current_reasoning_effort.as_deref() != Some(eff.as_str()) {
                        match self
                            .dialect
                            .apply_model_and_effort(
                                &rpc,
                                session_id,
                                state.clone(),
                                None,
                                Some(&eff),
                            )
                            .await
                        {
                            Ok(next) => state = next,
                            Err(err) => {
                                tracing::warn!(
                                    runtime = self.dialect.runtime().as_str(),
                                    session_id = %session_id,
                                    effort = %eff,
                                    error = %err,
                                    "failed to apply default reasoning effort on ACP create; continuing"
                                );
                            }
                        }
                    }
                }
            }
        }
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
            name: worker_name,
            available_commands: worker_commands,
            prompts: Arc::new(StdMutex::new(PromptTracker::default())),
            next_turn_seq: AtomicU64::new(1),
            activity_cb: Arc::clone(&self.activity_cb),
            terminal_event_cb: Arc::clone(&self.terminal_event_cb),
            terminal_hub: self.terminal_hub.clone(),
        });

        let previous = self
            .workers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session_id.to_string(), Arc::clone(&worker));
        if let Some(prev) = previous {
            prev.close(false, self.close_timeout()).await;
        }
        self.notify_activity(session_id);
        Ok(worker)
    }

    async fn ensure_worker(
        &self,
        session_id: &str,
        cwd: &str,
    ) -> RuntimeResult<Arc<ManagedAcpSession>> {
        self.ensure_worker_with_effort(session_id, cwd, None).await
    }

    async fn ensure_worker_with_effort(
        &self,
        session_id: &str,
        cwd: &str,
        preferred_effort: Option<&str>,
    ) -> RuntimeResult<Arc<ManagedAcpSession>> {
        if let Some(worker) = self.get_live_worker(session_id) {
            return Ok(worker);
        }
        let lock = self.session_open_lock(session_id).await;
        let _guard = lock.lock().await;
        if let Some(worker) = self.get_live_worker(session_id) {
            return Ok(worker);
        }
        self.open_worker_locked(session_id, cwd, None, preferred_effort, true)
            .await
    }

    /// Allocate a brand-new ACP session via `session/new`, close the metadata handle,
    /// and immediately open a hosted worker with Conflua MCP, system prompt append,
    /// permission mode, and requested model/reasoning effort.
    pub async fn create_session(
        &self,
        working_path: &str,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        let session_id = self.allocate_session(working_path).await?;
        let lock = self.session_open_lock(&session_id).await;
        let _guard = lock.lock().await;
        let worker = self
            .open_worker_locked(&session_id, working_path, model, reasoning_effort, false)
            .await?;
        self.invalidate_session_list_cache();
        Ok(worker.snapshot())
    }

    pub fn active_worker_session_ids(&self) -> Vec<String> {
        let mut map = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, w| w.is_alive());
        map.keys().cloned().collect()
    }

    pub fn session_presence(&self, session_id: &str) -> (SessionStatus, String) {
        let rt = self.dialect.runtime();
        let status = self
            .get_live_worker(session_id)
            .map(|w| w.status())
            .unwrap_or(SessionStatus::Offline);
        (status, activity_label(rt, status))
    }

    pub async fn open_session(&self, session_id: &str, cwd: &str) -> RuntimeResult<AcpOpenState> {
        let worker = self.ensure_worker(session_id, cwd).await?;
        Ok(worker.open_state())
    }

    /// Resume an ACP session, verifying its existence when no live worker is attached and
    /// preserving any real session title (never overwriting DB titles with a bare UUID).
    pub async fn resume_session_info(
        &self,
        session_id: &str,
        cwd: &str,
    ) -> RuntimeResult<SessionInfo> {
        self.resume_session_info_with_effort(session_id, cwd, None)
            .await
    }

    pub async fn resume_session_info_with_effort(
        &self,
        session_id: &str,
        cwd: &str,
        preferred_effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        if let Some(worker) = self.get_live_worker(session_id) {
            return Ok(worker.snapshot());
        }
        let sessions = self.list_sessions(None).await?;
        let summary = sessions
            .into_iter()
            .find(|s| s.id.eq_ignore_ascii_case(session_id))
            .ok_or_else(|| RuntimeError::SessionUnavailable {
                runtime: self.dialect.runtime().as_str().to_string(),
                message: format!(
                    "{} 中不存在该会话或会话已失效 (session not found: {session_id})",
                    self.dialect.display_name()
                ),
            })?;
        let resolved_cwd = if !cwd.trim().is_empty() {
            cwd.to_string()
        } else if let Some(ref s_cwd) = summary.cwd {
            if !s_cwd.trim().is_empty() {
                s_cwd.clone()
            } else {
                return Err(RuntimeError::SessionUnavailable {
                    runtime: self.dialect.runtime().as_str().to_string(),
                    message: format!(
                        "无法定位 {} 会话工作目录 (session not found: {session_id})",
                        self.dialect.display_name()
                    ),
                });
            }
        } else {
            return Err(RuntimeError::SessionUnavailable {
                runtime: self.dialect.runtime().as_str().to_string(),
                message: format!(
                    "无法定位 {} 会话工作目录 (session not found: {session_id})",
                    self.dialect.display_name()
                ),
            });
        };
        let worker = self
            .ensure_worker_with_effort(session_id, &resolved_cwd, preferred_effort)
            .await?;
        let mut snap = worker.snapshot();
        let has_real_summary_title = !summary.name.trim().is_empty()
            && !summary.name.eq_ignore_ascii_case(session_id)
            && summary.name != "未命名会话";
        let worker_has_real_title = !snap.name.trim().is_empty()
            && !snap.name.eq_ignore_ascii_case(session_id)
            && snap.name != "未命名会话";
        if !worker_has_real_title {
            if has_real_summary_title {
                snap.name = summary.name;
            } else {
                // Leave empty so callers do not overwrite existing DB title with a bare UUID.
                snap.name = String::new();
            }
        }
        Ok(snap)
    }

    pub async fn session_model_state(
        &self,
        session_id: &str,
        cwd: Option<&str>,
    ) -> RuntimeResult<(Option<String>, Option<String>, Vec<ModelInfo>)> {
        self.session_model_state_with_effort(session_id, cwd, None)
            .await
    }

    pub async fn session_model_state_with_effort(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        preferred_effort: Option<&str>,
    ) -> RuntimeResult<(Option<String>, Option<String>, Vec<ModelInfo>)> {
        let worker = match self.get_live_worker(session_id) {
            Some(w) => w,
            None => {
                let resolved_cwd = cwd.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(".");
                self.ensure_worker_with_effort(session_id, resolved_cwd, preferred_effort)
                    .await?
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
        let mut known_models: Vec<ModelInfo> = current
            .available_models
            .iter()
            .cloned()
            .map(ModelInfo::from)
            .collect();
        if known_models.is_empty() {
            known_models = self.list_models(None).await.unwrap_or_default();
        }
        if let Some(req_model) = model.map(str::trim).filter(|s| !s.is_empty()) {
            if !known_models.is_empty() {
                let Some(selected) = known_models.iter().find(|m| m.model_id == req_model) else {
                    return Err(RuntimeError::RpcRejected {
                        runtime: self.dialect.runtime().as_str().to_string(),
                        code: -32602,
                        message: "模型已不可用，请刷新列表".into(),
                        data: Some(json!({ "confluaCode": "session_model_not_available" })),
                    });
                };
                if let Some(req_effort) = reasoning_effort.map(str::trim).filter(|s| !s.is_empty())
                {
                    if !selected.supported_reasoning_efforts.is_empty()
                        && !selected
                            .supported_reasoning_efforts
                            .iter()
                            .any(|e| e == req_effort)
                    {
                        return Err(RuntimeError::RpcRejected {
                            runtime: self.dialect.runtime().as_str().to_string(),
                            code: -32602,
                            message: "推理强度不受当前模型支持，请刷新列表".into(),
                            data: Some(json!({ "confluaCode": "session_model_update_rejected" })),
                        });
                    }
                }
            }
        }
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
            let cache_key = workspace_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            if let Some(hit) = self.cached_session_list(&cache_key) {
                return Ok(hit);
            }

            // Singleflight per `(runtime, workspace_path)`: coalesce concurrent misses onto one
            // short-lived metadata RPC subprocess.
            let sf_lock = self.session_list_lock_for(&cache_key);
            let _sf_guard = sf_lock.lock().await;
            if let Some(hit) = self.cached_session_list(&cache_key) {
                return Ok(hit);
            }

            // Short-lived metadata RPC process; always closed immediately after session/list.
            let (rpc, _init) = self
                .spawn_initialized_rpc(&self.config.command, None, None)
                .await?;
            let mut params = json!({});
            if let Some(ref cwd) = cache_key {
                params["cwd"] = Value::String(cwd.clone());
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
                        .unwrap_or(SessionStatus::Offline);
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
            if let Ok(mut cache) = self.session_list_cache.lock() {
                if cache.len() >= MAX_ACP_SESSION_LIST_CACHE_ENTRIES
                    && !cache.contains_key(&cache_key)
                {
                    cache.clear();
                }
                cache.insert(
                    cache_key,
                    CachedSessionList {
                        fetched_at: Instant::now(),
                        sessions: out.clone(),
                    },
                );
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
            // Async singleflight: coalesce concurrent cache-miss CLI probes onto one process.
            let _sf_guard = self.model_refresh_lock.lock().await;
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
                .ensure_worker_with_effort(
                    &request.target_session_id,
                    &request.workspace_path,
                    request.preferred_reasoning_effort.as_deref(),
                )
                .await?;
            worker
                .submit_prompt(request.render_text(), &request.images)
                .await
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
                let was_alive = worker.is_alive();
                worker.close(true, self.close_timeout()).await;
                self.invalidate_session_list_cache();
                self.notify_activity(session_id);
                if was_alive {
                    return Ok(());
                }
            }
            let sessions = self.list_sessions(None).await?;
            let exists = sessions
                .iter()
                .any(|s| s.id.eq_ignore_ascii_case(session_id));
            if !exists {
                return Err(RuntimeError::SessionUnavailable {
                    runtime: self.dialect.runtime().as_str().to_string(),
                    message: format!(
                        "{} 中不存在该会话或会话已失效 (session not found: {session_id})",
                        self.dialect.display_name()
                    ),
                });
            }
            self.invalidate_session_list_cache();
            self.notify_activity(session_id);
            Ok(())
        })
    }

    fn shutdown<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.invalidate_session_list_cache();
            let all_workers: Vec<Arc<ManagedAcpSession>> = self
                .workers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .drain()
                .map(|(_, w)| w)
                .collect();
            let close_remote = self.dialect.runtime() == RuntimeKind::Grok;
            let timeout = self.close_timeout();
            for worker in all_workers {
                worker.close(close_remote, timeout).await;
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
            images: vec![],
            steer_if_active: false,
            preferred_reasoning_effort: None,
        }
    }

    fn write_stub_acp(dir: &std::path::Path) -> String {
        let script = dir.join("stub_acp.py");
        let body = r#"import json, os, sys, threading, time
sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")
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
        cfg.timeout = Duration::from_millis(600);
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

        // Wait for the 1.2s slow prompt to complete in the background (2x config.timeout).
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
        assert_eq!(agy.session_presence("s-a").0, SessionStatus::Offline);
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

    fn write_strict_stateful_stub_acp(dir: &std::path::Path) -> (String, std::path::PathBuf) {
        let state_path = dir.join("strict_sessions.json");
        let calls_path = dir.join("strict_calls.jsonl");
        let lock_path = dir.join("strict_sessions.lock");
        fs::write(&state_path, r#"{"sessions":{}}"#).unwrap();

        let script = dir.join("strict_stub_acp.py");
        let body = format!(
            r#"import json, os, sys, threading, time, uuid
from contextlib import contextmanager
from pathlib import Path

sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")

STATE_FILE = Path({state:?})
CALLS_FILE = Path({calls:?})
LOCK_FILE = Path({lock:?})

if os.name == "nt":
    import msvcrt

    @contextmanager
    def file_lock():
        with LOCK_FILE.open("a+b") as lf:
            while True:
                try:
                    lf.seek(0)
                    msvcrt.locking(lf.fileno(), msvcrt.LK_NBLCK, 1)
                    break
                except OSError:
                    time.sleep(0.005)
            try:
                yield
            finally:
                lf.seek(0)
                msvcrt.locking(lf.fileno(), msvcrt.LK_UNLCK, 1)
else:
    import fcntl

    @contextmanager
    def file_lock():
        with LOCK_FILE.open("a+", encoding="utf-8") as lf:
            fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
            try:
                yield
            finally:
                fcntl.flock(lf.fileno(), fcntl.LOCK_UN)

is_grok = "agent" in sys.argv
thought_key = "reasoning_effort" if is_grok else "thought_level"
default_model = "grok-3-mini" if is_grok else "gemini-4-carbon"
model_options = (
    [{{"value": "grok-3-mini", "name": "Grok 3 Mini"}}, {{"value": "grok-4", "name": "Grok 4"}}]
    if is_grok
    else [
        {{"value": "gemini-4-carbon", "name": "Gemini 4 Carbon"}},
        {{"value": "gemini-4-neon", "name": "Gemini 4 Neon"}},
    ]
)

write_lock = threading.Lock()
pending_prompts = {{}}
pending_lock = threading.Lock()

def send(obj):
    line = json.dumps(obj) + "\n"
    with write_lock:
        sys.stdout.write(line)
        sys.stdout.flush()

def record_call(method, params):
    with file_lock():
        with CALLS_FILE.open("a", encoding="utf-8") as fh:
            fh.write(json.dumps({{
                "pid": os.getpid(),
                "argv": sys.argv[1:],
                "method": method,
                "params": params,
            }}) + "\n")

def update_state(fn):
    with file_lock():
        doc = json.loads(STATE_FILE.read_text(encoding="utf-8"))
        res = fn(doc)
        STATE_FILE.write_text(json.dumps(doc), encoding="utf-8")
        return res

def make_config_options(rec):
    return [
        {{"id": "model", "currentValue": rec["model"], "options": model_options}},
        {{
            "id": thought_key,
            "currentValue": rec["effort"],
            "options": [{{"value": "low"}}, {{"value": "medium"}}, {{"value": "high"}}, {{"value": "xhigh"}}],
        }},
    ]

def handle_delayed_prompt(req_id, delay):
    time.sleep(delay)
    send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    record_call(method, params)

    if method == "initialize":
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"protocolVersion": 1}}}})
    elif method == "session/new":
        if "--omit-session-id" in sys.argv:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
            continue
        def _create(doc):
            sid = str(uuid.uuid4())
            doc["sessions"][sid] = {{
                "cwd": params.get("cwd", ""),
                "model": default_model,
                "effort": "high",
                "mode": None,
                "closed": False,
            }}
            return sid
        sid = update_state(_create)
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": sid}}}})
    elif method == "session/resume":
        sid = str(params.get("sessionId") or "")
        def _resume(doc):
            rec = doc["sessions"].get(sid)
            if rec is None:
                return None
            rec["closed"] = False
            return dict(rec)
        rec = update_state(_resume)
        if rec is None:
            send({{
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {{
                    "code": -32000,
                    "message": f"Failed to read session {{sid}}; retry, or load it with session/load",
                }},
            }})
        else:
            send({{
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {{"configOptions": make_config_options(rec)}},
            }})
    elif method == "session/set_config_option":
        sid = str(params.get("sessionId") or "")
        cid = params.get("configId")
        val = params.get("value")
        def _set_opt(doc):
            rec = doc["sessions"].get(sid)
            if rec is None:
                return None
            if cid == "model":
                rec["model"] = val
            elif cid == thought_key:
                rec["effort"] = val
            elif cid == "mode":
                rec["mode"] = val
            return dict(rec)
        rec = update_state(_set_opt)
        if rec is None:
            send({{"jsonrpc": "2.0", "id": req_id, "error": {{"code": -32000, "message": "Unknown session"}}}})
        else:
            send({{
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {{"configOptions": make_config_options(rec)}},
            }})
    elif method == "session/close":
        sid = str(params.get("sessionId") or "")
        def _close(doc):
            rec = doc["sessions"].get(sid)
            if rec is None:
                return False
            rec["closed"] = True
            return True
        ok = update_state(_close)
        if ok:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
        else:
            send({{"jsonrpc": "2.0", "id": req_id, "error": {{"code": -32000, "message": "Unknown session"}}}})
    elif method == "session/prompt":
        prompt_text = ((params.get("prompt") or [{{}}])[0]).get("text", "")
        sid = str(params.get("sessionId") or "")
        if "HANG_UNTIL_CANCEL" in prompt_text:
            with pending_lock:
                pending_prompts.setdefault(sid, []).append(req_id)
        elif "SLOW_PROMPT" in prompt_text:
            threading.Thread(target=handle_delayed_prompt, args=(req_id, 0.4), daemon=True).start()
        else:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
    elif method == "session/cancel":
        sid = str(params.get("sessionId") or "")
        with pending_lock:
            waiting = pending_prompts.pop(sid, [])
        for wid in waiting:
            send({{"jsonrpc": "2.0", "id": wid, "result": {{"stopReason": "cancelled"}}}})
    else:
        if req_id is not None:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
"#,
            state = state_path.to_string_lossy(),
            calls = calls_path.to_string_lossy(),
            lock = lock_path.to_string_lossy(),
        );
        fs::write(&script, body).unwrap();
        (script.display().to_string(), calls_path)
    }

    fn read_logged_calls(path: &std::path::Path) -> Vec<Value> {
        fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn create_session_antigravity_uses_session_new_applies_mode_model_effort_and_delivers_nonblocking(
    ) {
        let dir = tempdir().unwrap();
        let (script, calls_path) = write_strict_stateful_stub_acp(dir.path());
        let mut cfg = AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081");
        cfg.permission = "sandbox-auto".into();
        let agy = AcpRuntimeAdapter::new(AntigravityDialect, cfg);

        // Sanity check: calling open_session/session/resume with a fabricated UUID fails just like real `agy`.
        let fake_sid = crate::agent_setup::types::new_uuid_v4().to_string();
        let resume_err = agy
            .open_session(&fake_sid, "/tmp/ws-agy")
            .await
            .unwrap_err();
        assert!(
            matches!(
                resume_err,
                RuntimeError::RpcRejected { ref message, .. }
                    if message.contains("Failed to read session")
            ),
            "expected RpcRejected for unknown session ID, got {resume_err:?}"
        );

        let info = agy
            .create_session("/tmp/ws-agy", Some("gemini-4-neon"), Some("low"))
            .await
            .unwrap();
        assert!(
            uuid::Uuid::parse_str(&info.id).is_ok(),
            "expected real UUID from session/new, got {}",
            info.id
        );
        assert_eq!(info.runtime, RuntimeKind::Antigravity);
        assert_eq!(info.provider, "antigravity");
        assert_eq!(info.status, SessionStatus::Idle);
        assert_eq!(info.model.as_deref(), Some("gemini-4-neon"));
        assert_eq!(info.reasoning_effort.as_deref(), Some("low"));
        assert_eq!(info.cwd.as_deref(), Some("/tmp/ws-agy"));
        assert_eq!(agy.session_presence(&info.id).0, SessionStatus::Idle);

        // Immediately deliver a slow prompt without spawning/resuming a new session.
        let mut req = make_req(&info.id, 1, "SLOW_PROMPT");
        req.workspace_path = "/tmp/ws-agy".into();
        let start = Instant::now();
        let receipt = agy.deliver(&req).await.unwrap();
        assert!(receipt.submission_id.starts_with("acp-"));
        assert!(start.elapsed() < Duration::from_millis(250));
        assert_eq!(agy.session_presence(&info.id).0, SessionStatus::Active);

        let mut finished = false;
        for _ in 0..30 {
            if agy.session_presence(&info.id).0 == SessionStatus::Idle {
                finished = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(finished, "slow prompt should complete and return to Idle");

        agy.close_session(&info.id).await.unwrap();
        assert_eq!(agy.session_presence(&info.id).0, SessionStatus::Offline);

        let calls = read_logged_calls(&calls_path);
        // Filter out the initial negative open_session attempt on fake_sid.
        let new_call = calls
            .iter()
            .find(|c| c.get("method").and_then(Value::as_str) == Some("session/new"))
            .expect("session/new must be called");
        let alloc_pid = new_call.get("pid").and_then(Value::as_i64).unwrap();
        let alloc_argv: Vec<&str> = new_call["argv"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(!alloc_argv.contains(&"--sandbox"));
        assert_eq!(new_call["params"]["cwd"].as_str(), Some("/tmp/ws-agy"));
        assert_eq!(new_call["params"]["mcpServers"], json!([]));

        // Allocator process must close its temporary session handle before worker resumes it.
        assert!(calls.iter().any(|c| {
            c.get("pid").and_then(Value::as_i64) == Some(alloc_pid)
                && c.get("method").and_then(Value::as_str) == Some("session/close")
                && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
        }));

        // Exactly one session/resume for the real session ID on the worker process (not re-resumed on deliver).
        let resume_calls: Vec<&Value> = calls
            .iter()
            .filter(|c| {
                c.get("method").and_then(Value::as_str) == Some("session/resume")
                    && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
            })
            .collect();
        assert_eq!(resume_calls.len(), 1);
        let worker_resume = resume_calls[0];
        let worker_pid = worker_resume.get("pid").and_then(Value::as_i64).unwrap();
        assert_ne!(worker_pid, alloc_pid);
        let worker_argv: Vec<&str> = worker_resume["argv"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(worker_argv.contains(&"--sandbox"));
        assert_eq!(
            worker_resume["params"]["_meta"]["antigravity"]["systemPrompt"]["append"]
                .as_str()
                .map(|s| !s.is_empty()),
            Some(true)
        );
        let mcp_env = worker_resume["params"]["mcpServers"][0]["env"]
            .as_array()
            .unwrap();
        assert!(mcp_env
            .iter()
            .any(|e| e["name"] == "CONFLUA_SESSION_ID" && e["value"] == info.id));
        assert!(mcp_env
            .iter()
            .any(|e| e["name"] == "CONFLUA_URL" && e["value"] == "http://127.0.0.1:9081"));

        let worker_config_calls: Vec<(&str, &str)> = calls
            .iter()
            .filter(|c| {
                c.get("pid").and_then(Value::as_i64) == Some(worker_pid)
                    && c.get("method").and_then(Value::as_str) == Some("session/set_config_option")
            })
            .map(|c| {
                (
                    c["params"]["configId"].as_str().unwrap_or(""),
                    c["params"]["value"].as_str().unwrap_or(""),
                )
            })
            .collect();
        assert_eq!(
            worker_config_calls,
            vec![
                ("mode", "auto"),
                ("model", "gemini-4-neon"),
                ("thought_level", "low"),
            ]
        );

        // Worker also called session/close when close_session ran.
        assert!(calls.iter().any(|c| {
            c.get("pid").and_then(Value::as_i64) == Some(worker_pid)
                && c.get("method").and_then(Value::as_str) == Some("session/close")
                && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
        }));
    }

    #[tokio::test]
    async fn create_session_grok_uses_session_new_applies_model_effort_and_keeps_worker_ready() {
        let dir = tempdir().unwrap();
        let (script, calls_path) = write_strict_stateful_stub_acp(dir.path());
        let grok = AcpRuntimeAdapter::new(
            GrokDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script, "agent".into()],
                "http://127.0.0.1:9081",
            ),
        );

        let fake_sid = crate::agent_setup::types::new_uuid_v4().to_string();
        assert!(matches!(
            grok.open_session(&fake_sid, "/tmp/ws-grok").await,
            Err(RuntimeError::RpcRejected { .. })
        ));

        let info = grok
            .create_session("/tmp/ws-grok", Some("grok-4"), Some("low"))
            .await
            .unwrap();
        assert!(uuid::Uuid::parse_str(&info.id).is_ok());
        assert_eq!(info.runtime, RuntimeKind::Grok);
        assert_eq!(info.provider, "grok");
        assert_eq!(info.status, SessionStatus::Idle);
        assert_eq!(info.model.as_deref(), Some("grok-4"));
        assert_eq!(info.reasoning_effort.as_deref(), Some("low"));
        assert_eq!(info.cwd.as_deref(), Some("/tmp/ws-grok"));

        // New Grok worker handles non-blocking prompt immediately and still defers concurrent prompts.
        let mut req1 = make_req(&info.id, 1, "HANG_UNTIL_CANCEL");
        req1.workspace_path = "/tmp/ws-grok".into();
        let receipt = grok.deliver(&req1).await.unwrap();
        assert!(receipt.submission_id.starts_with("acp-"));
        assert_eq!(grok.session_presence(&info.id).0, SessionStatus::Active);

        let mut req2 = make_req(&info.id, 2, "second");
        req2.workspace_path = "/tmp/ws-grok".into();
        assert!(matches!(
            grok.deliver(&req2).await,
            Err(RuntimeError::DeliveryDeferred { ref runtime, .. }) if runtime == "grok"
        ));

        grok.interrupt(&info.id).await.unwrap();
        for _ in 0..30 {
            if grok.session_presence(&info.id).0 == SessionStatus::Idle {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(grok.session_presence(&info.id).0, SessionStatus::Idle);
        grok.shutdown().await;

        let calls = read_logged_calls(&calls_path);
        let new_call = calls
            .iter()
            .find(|c| c.get("method").and_then(Value::as_str) == Some("session/new"))
            .expect("Grok create_session must call session/new");
        let alloc_argv: Vec<&str> = new_call["argv"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(!alloc_argv.contains(&"--always-approve"));

        let worker_resume = calls
            .iter()
            .find(|c| {
                c.get("method").and_then(Value::as_str) == Some("session/resume")
                    && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
            })
            .expect("Grok worker must resume allocated session");
        let worker_pid = worker_resume.get("pid").and_then(Value::as_i64).unwrap();
        let worker_argv: Vec<&str> = worker_resume["argv"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(worker_argv.contains(&"--always-approve"));
        assert!(worker_resume["params"]["_meta"]["rules"]
            .as_str()
            .is_some_and(|s| !s.is_empty()));

        let worker_config_calls: Vec<(&str, &str)> = calls
            .iter()
            .filter(|c| {
                c.get("pid").and_then(Value::as_i64) == Some(worker_pid)
                    && c.get("method").and_then(Value::as_str) == Some("session/set_config_option")
            })
            .map(|c| {
                (
                    c["params"]["configId"].as_str().unwrap_or(""),
                    c["params"]["value"].as_str().unwrap_or(""),
                )
            })
            .collect();
        assert_eq!(
            worker_config_calls,
            vec![("model", "grok-4"), ("reasoning_effort", "low")]
        );
        // Shutdown closes remote Grok session cleanly.
        assert!(calls.iter().any(|c| {
            c.get("pid").and_then(Value::as_i64) == Some(worker_pid)
                && c.get("method").and_then(Value::as_str) == Some("session/close")
                && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
        }));
    }

    #[tokio::test]
    async fn create_session_rejects_invalid_effort_without_leaking_worker_and_rejects_missing_id() {
        let dir = tempdir().unwrap();
        let (script, _calls_path) = write_strict_stateful_stub_acp(dir.path());
        let agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script.clone()],
                "http://127.0.0.1:9081",
            ),
        );
        let err = agy
            .create_session("/tmp", Some("gemini-4-neon"), Some("bogus-effort"))
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RuntimeError::RpcRejected { code: -32602, .. }
        ));
        assert!(agy.workers.lock().unwrap().is_empty());

        let broken_agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script, "--omit-session-id".into()],
                "http://127.0.0.1:9081",
            ),
        );
        let missing_err = broken_agy
            .create_session("/tmp", Some("gemini-4-neon"), None)
            .await
            .unwrap_err();
        assert!(matches!(
            missing_err,
            RuntimeError::Disconnected { ref message, .. }
                if message.contains("did not return a sessionId")
        ));
    }

    fn write_streaming_events_stub_acp(dir: &std::path::Path) -> String {
        let script = dir.join("streaming_events_stub_acp.py");
        let body = r#"import json, os, sys, threading, time

sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")

write_lock = threading.Lock()
pending_lock = threading.Lock()
pending_prompts = {}

def send(obj):
    line = json.dumps(obj) + "\n"
    with write_lock:
        sys.stdout.write(line)
        sys.stdout.flush()

def notify_update(sid, update):
    params = {"update": update}
    if sid is not None:
        params["sessionId"] = sid
    send({"jsonrpc": "2.0", "method": "session/update", "params": params})

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}

    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": 1}})
    elif method == "session/resume":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "configOptions": [
                    {"id": "model", "currentValue": "gemini-4-neon", "options": [{"value": "gemini-4-neon"}]}
                ]
            },
        })
    elif method == "session/prompt":
        sid = str(params.get("sessionId") or "")
        text = ((params.get("prompt") or [{}])[0]).get("text", "")
        if "FULL_TURN" in text:
            # Foreign sessionId update must be filtered out before reaching normalizer.
            notify_update("wrong-session", {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "FOREIGN_LEAK"},
            })
            notify_update(sid, {
                "sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "planning patch"},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-edit",
                "kind": "edit",
                "title": "Edit src/main.rs",
                "rawInput": {"path": "src/main.rs"},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-edit",
                "status": "in_progress",
                "rawOutput": "writing file",
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-edit",
                "status": "completed",
                "content": [{
                    "type": "diff",
                    "path": "src/main.rs",
                    "oldText": "let x = 1;\n",
                    "newText": "let x = 2;\n",
                }],
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-mcp",
                "title": "MCP Tool message_publish",
                "rawInput": {"content": "all done", "mentioned_member_ids": ["u1"]},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-mcp",
                "status": "completed",
                "rawOutput": json.dumps({
                    "requestId": "req_live_1",
                    "data": {"seq": 9, "recipientIds": ["u1"]},
                }),
            })
            notify_update(sid, {
                "sessionUpdate": "plan",
                "entries": [{"content": "Ship fix", "status": "completed"}],
            })
            notify_update(sid, {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "Done!"},
            })
            notify_update(None, {
                "sessionUpdate": "available_commands_update",
                "availableCommands": [{"name": "lint", "description": "Run lint"}],
            })
            notify_update(None, {
                "sessionUpdate": "session_info_update",
                "title": "Refactored   Session",
            })
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        elif "CANCEL_MID_TOOL" in text:
            notify_update(sid, {
                "sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "starting long command"},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-long",
                "kind": "execute",
                "title": "cargo test",
            })
            with pending_lock:
                pending_prompts.setdefault(sid, []).append(req_id)
        elif "CRASH_MID_TURN" in text:
            notify_update(sid, {
                "sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "about to crash"},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-crash",
                "kind": "execute",
                "title": "boom",
            })
            time.sleep(0.05)
            os._exit(1)
        elif "RENAME_ONLY" in text:
            notify_update(None, {
                "sessionUpdate": "session_info_update",
                "title": "Survived Panic",
            })
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        else:
            notify_update(sid, {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "quick reply"},
            })
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
    elif method == "session/cancel":
        sid = str(params.get("sessionId") or "")
        with pending_lock:
            waiting = pending_prompts.pop(sid, [])
        for wid in waiting:
            send({"jsonrpc": "2.0", "id": wid, "result": {"stopReason": "cancelled"}})
    else:
        if req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "result": {}})
"#;
        fs::write(&script, body).unwrap();
        script.display().to_string()
    }

    fn event_turn_id(ev: &TerminalActivityEvent) -> Option<&str> {
        match ev {
            TerminalActivityEvent::TurnStarted { turn_id, .. }
            | TerminalActivityEvent::TurnFinished { turn_id, .. }
            | TerminalActivityEvent::ReasoningDelta { turn_id, .. }
            | TerminalActivityEvent::ReasoningCompleted { turn_id, .. }
            | TerminalActivityEvent::StepStarted { turn_id, .. }
            | TerminalActivityEvent::StepOutputDelta { turn_id, .. }
            | TerminalActivityEvent::StepFinished { turn_id, .. }
            | TerminalActivityEvent::PlanUpdated { turn_id, .. }
            | TerminalActivityEvent::AssistantDelta { turn_id, .. }
            | TerminalActivityEvent::AssistantCompleted { turn_id, .. } => Some(turn_id.as_str()),
            TerminalActivityEvent::Error { turn_id, .. } => turn_id.as_deref(),
        }
    }

    #[tokio::test]
    async fn managed_acp_session_with_normalizer_runs_full_turn_without_implicit_turns_or_duplicates(
    ) {
        use crate::acp::terminal::AcpEventNormalizer;
        use crate::terminal::{
            ConfluaMcpFieldValue, TerminalFileAction, TerminalPlanStatus, TerminalStepKind,
            TerminalStepStatus,
        };

        let dir = tempdir().unwrap();
        let script = write_streaming_events_stub_acp(dir.path());
        let hub = TerminalHub::default();
        let normalizer = Arc::new(AcpEventNormalizer::new(hub.clone()));

        // Intentionally attach BOTH `with_terminal_hub` and `with_terminal_event_handler`
        // to prove legacy direct hub TurnStarted/TurnFinished writes are suppressed once
        // the unified handler is configured.
        let agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
        )
        .with_terminal_hub(hub.clone())
        .with_terminal_event_handler(normalizer.as_handler());

        agy.deliver(&make_req("s-e2e", 1, "FULL_TURN"))
            .await
            .unwrap();

        let mut finished = false;
        for _ in 0..40 {
            let sub = hub.subscribe_events("s-e2e").unwrap();
            if sub
                .initial_events
                .iter()
                .any(|e| matches!(e, TerminalActivityEvent::TurnFinished { .. }))
            {
                finished = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(finished, "full turn should complete with TurnFinished");

        let events = hub
            .subscribe_events("s-e2e")
            .unwrap()
            .initial_events
            .clone();
        let types: Vec<&str> = events
            .iter()
            .map(TerminalActivityEvent::event_type)
            .collect();
        assert_eq!(
            types,
            vec![
                "turn_started",
                "reasoning_delta",
                "reasoning_completed",
                "step_started",
                "step_output_delta",
                "step_finished",
                "step_started",
                "step_finished",
                "plan_updated",
                "assistant_delta",
                "assistant_completed",
                "turn_finished",
            ]
        );
        // Every event shares the exact same turn_id (no implicit turn, no duplicate TurnStarted/Finished).
        let tid = event_turn_id(&events[0]).unwrap().to_string();
        assert_eq!(tid, "acp-turn-1");
        for ev in &events {
            assert_eq!(event_turn_id(ev), Some(tid.as_str()));
        }

        // Verify edit diff, confluaSummary, plan, durationMs, and filtered foreign sessionId.
        assert!(events.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::StepFinished {
                item_id,
                kind: TerminalStepKind::FileChange,
                status: TerminalStepStatus::Completed,
                files: Some(files),
                ..
            } if item_id == "tc-edit"
                && files.len() == 1
                && files[0].path == "src/main.rs"
                && files[0].action == TerminalFileAction::Update
                && files[0].diff.as_deref().is_some_and(|d| d.contains("-let x = 1;") && d.contains("+let x = 2;"))
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::StepFinished {
                item_id,
                kind: TerminalStepKind::Mcp,
                conflua_summary: Some(summary),
                ..
            } if item_id == "tc-mcp"
                && summary.action_key == "message_publish"
                && summary.fields.get("seq") == Some(&ConfluaMcpFieldValue::Int(9))
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::PlanUpdated { entries, .. }
                if entries.len() == 1
                    && entries[0].text == "Ship fix"
                    && entries[0].status == TerminalPlanStatus::Completed
        )));
        assert!(matches!(
            events.last(),
            Some(TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Completed,
                duration_ms: Some(_),
                error: None,
                ..
            })
        ));
        let ansi_text =
            String::from_utf8_lossy(&hub.subscribe("s-e2e").unwrap().initial_bytes).to_string();
        assert!(!ansi_text.contains("FOREIGN_LEAK"));

        // Verify session_info_update & available_commands_update were processed on the worker.
        let worker = agy.get_live_worker("s-e2e").expect("worker alive");
        assert_eq!(worker.snapshot().name, "Refactored Session");
        assert_eq!(
            worker.available_commands.lock().unwrap().as_slice(),
            &[AcpCommandOption {
                name: "lint".into(),
                description: "Run lint".into(),
            }]
        );

        agy.shutdown().await;
    }

    #[tokio::test]
    async fn managed_acp_session_closes_streams_on_cancel_process_crash_and_send_failure() {
        use crate::acp::terminal::AcpEventNormalizer;
        use crate::terminal::TerminalStepStatus;

        let dir = tempdir().unwrap();
        let script = write_streaming_events_stub_acp(dir.path());
        let hub = TerminalHub::default();
        let normalizer = Arc::new(AcpEventNormalizer::new(hub.clone()));

        let agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
        )
        .with_terminal_event_handler(normalizer.as_handler());

        // 1. Cancel mid-tool -> ReasoningCompleted + StepFinished(Failed) + TurnFinished(Cancelled).
        agy.deliver(&make_req("s-cancel-norm", 1, "CANCEL_MID_TOOL"))
            .await
            .unwrap();
        // Wait until tool_call notification arrives so we know the turn is actively mid-tool.
        for _ in 0..30 {
            let sub = hub.subscribe_events("s-cancel-norm").unwrap();
            if sub
                .initial_events
                .iter()
                .any(|e| matches!(e, TerminalActivityEvent::StepStarted { .. }))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        agy.interrupt("s-cancel-norm").await.unwrap();
        for _ in 0..40 {
            let sub = hub.subscribe_events("s-cancel-norm").unwrap();
            if sub
                .initial_events
                .iter()
                .any(|e| matches!(e, TerminalActivityEvent::TurnFinished { .. }))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let cancel_evs = hub
            .subscribe_events("s-cancel-norm")
            .unwrap()
            .initial_events
            .clone();
        let cancel_tid = event_turn_id(&cancel_evs[0]).unwrap().to_string();
        for ev in &cancel_evs {
            assert_eq!(event_turn_id(ev), Some(cancel_tid.as_str()));
        }
        assert!(cancel_evs.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::StepFinished {
                item_id,
                status: TerminalStepStatus::Failed,
                ..
            } if item_id == "tc-long"
        )));
        assert!(matches!(
            cancel_evs.last(),
            Some(TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Cancelled,
                duration_ms: Some(_),
                ..
            })
        ));

        // 2. Child process crashes/EOFs mid-turn -> background task closes turn as Failed.
        agy.deliver(&make_req("s-crash", 1, "CRASH_MID_TURN"))
            .await
            .unwrap();
        for _ in 0..40 {
            let sub = hub.subscribe_events("s-crash").unwrap();
            if sub
                .initial_events
                .iter()
                .any(|e| matches!(e, TerminalActivityEvent::TurnFinished { .. }))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let crash_evs = hub
            .subscribe_events("s-crash")
            .unwrap()
            .initial_events
            .clone();
        let crash_tid = event_turn_id(&crash_evs[0]).unwrap().to_string();
        for ev in &crash_evs {
            assert_eq!(event_turn_id(ev), Some(crash_tid.as_str()));
        }
        assert!(matches!(
            crash_evs.last(),
            Some(TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Failed,
                error: Some(_),
                duration_ms: Some(_),
                ..
            })
        ));

        // 3. send_request failure immediately backfills prompt_finished(failed) under same turn_id.
        agy.open_session("s-sendfail", "/tmp").await.unwrap();
        let dead_worker = agy.get_live_worker("s-sendfail").unwrap();
        dead_worker.rpc.close().await;
        let send_err = dead_worker.submit_prompt("will fail".into(), &[]).await;
        assert!(matches!(send_err, Err(RuntimeError::Disconnected { .. })));
        let fail_evs = hub
            .subscribe_events("s-sendfail")
            .unwrap()
            .initial_events
            .clone();
        assert_eq!(fail_evs.len(), 2);
        let fail_tid = event_turn_id(&fail_evs[0]).unwrap().to_string();
        assert_eq!(event_turn_id(&fail_evs[1]), Some(fail_tid.as_str()));
        assert!(matches!(
            &fail_evs[0],
            TerminalActivityEvent::TurnStarted { prompt: Some(p), .. } if p == "will fail"
        ));
        assert!(matches!(
            &fail_evs[1],
            TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Failed,
                error: Some(_),
                duration_ms: Some(_),
                ..
            }
        ));

        agy.shutdown().await;
    }

    #[tokio::test]
    async fn dynamic_terminal_event_handler_attaches_to_existing_worker_and_isolates_panics() {
        use crate::acp::terminal::AcpEventNormalizer;

        let dir = tempdir().unwrap();
        let script = write_streaming_events_stub_acp(dir.path());
        let hub = TerminalHub::default();
        let normalizer = Arc::new(AcpEventNormalizer::new(hub.clone()));

        let agy = AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
        );
        // Open worker BEFORE attaching handler.
        agy.open_session("s-dyn", "/tmp").await.unwrap();
        agy.set_terminal_event_handler(Some(normalizer.as_handler()));

        agy.deliver(&make_req("s-dyn", 1, "hello")).await.unwrap();
        for _ in 0..30 {
            let sub = hub.subscribe_events("s-dyn").unwrap();
            if sub
                .initial_events
                .iter()
                .any(|e| matches!(e, TerminalActivityEvent::TurnFinished { .. }))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let types: Vec<&str> = hub
            .subscribe_events("s-dyn")
            .unwrap()
            .initial_events
            .iter()
            .map(TerminalActivityEvent::event_type)
            .collect();
        assert_eq!(
            types,
            vec![
                "turn_started",
                "assistant_delta",
                "assistant_completed",
                "turn_finished",
            ]
        );

        // Replace with a panicking handler; worker must isolate panic and still apply session_info_update.
        agy.set_terminal_event_handler(Some(Arc::new(|_, _| {
            panic!("simulated terminal handler panic");
        })));
        agy.deliver(&make_req("s-dyn", 2, "RENAME_ONLY"))
            .await
            .unwrap();
        let worker = agy.get_live_worker("s-dyn").unwrap();
        let mut renamed = false;
        for _ in 0..30 {
            if worker.snapshot().name == "Survived Panic" {
                renamed = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            renamed,
            "worker must survive panicking terminal handler and still apply session_info_update"
        );
        agy.shutdown().await;
    }

    #[tokio::test]
    async fn list_sessions_uses_ttl_cache_and_singleflight_and_live_snapshot_avoids_spawn() {
        let dir = tempdir().unwrap();
        let counter_path = dir.path().join("list_count.txt");
        let script = dir.path().join("counting_acp.py");
        let body = format!(
            r#"import json, sys, time
from pathlib import Path
sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")
COUNTER = Path({counter:?})
def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    m = msg.get("method")
    rid = msg.get("id")
    if m == "initialize":
        send({{"jsonrpc":"2.0","id":rid,"result":{{"protocolVersion":1}}}})
    elif m == "session/list":
        time.sleep(0.06)
        with COUNTER.open("a", encoding="utf-8") as f:
            f.write("1\n")
        send({{"jsonrpc":"2.0","id":rid,"result":{{"sessions":[{{"sessionId":"s-live","title":"Live Demo","cwd":"/tmp"}}]}}}})
    elif m == "session/resume":
        send({{"jsonrpc":"2.0","id":rid,"result":{{"configOptions":[{{"id":"model","currentValue":"m-a","options":[{{"value":"m-a"}}]}}]}}}})
    else:
        send({{"jsonrpc":"2.0","id":rid,"result":{{}}}})
"#,
            counter = counter_path.to_string_lossy()
        );
        fs::write(&script, body).unwrap();

        let agy = Arc::new(AcpRuntimeAdapter::new(
            AntigravityDialect,
            AcpLaunchConfig::new(
                vec!["python3".into(), script.display().to_string()],
                "http://127.0.0.1:9081",
            ),
        ));

        // 4 concurrent calls on cold cache coalesce into 1 subprocess via singleflight.
        let (r1, r2, r3, r4) = tokio::join!(
            agy.list_sessions(Some("/tmp")),
            agy.list_sessions(Some("/tmp")),
            agy.list_sessions(Some("/tmp")),
            agy.list_sessions(Some("/tmp")),
        );
        assert_eq!(r1.unwrap()[0].id, "s-live");
        assert_eq!(r2.unwrap()[0].id, "s-live");
        assert_eq!(r3.unwrap()[0].id, "s-live");
        assert_eq!(r4.unwrap()[0].id, "s-live");

        // Subsequent call within 4s TTL also hits cache without spawning.
        let cached = agy.list_sessions(Some("/tmp")).await.unwrap();
        assert_eq!(cached.len(), 1);
        let spawns = fs::read_to_string(&counter_path)
            .unwrap_or_default()
            .lines()
            .count();
        assert_eq!(spawns, 1, "expected exactly 1 ACP session/list spawn");

        // Open live worker and confirm live_session_snapshot returns immediately without spawning.
        agy.open_session("s-live", "/tmp").await.unwrap();
        let snap = agy
            .live_session_snapshot("S-LIVE")
            .expect("must find live worker case-insensitively");
        assert_eq!(snap.status, SessionStatus::Idle);
        let spawns_after = fs::read_to_string(&counter_path)
            .unwrap_or_default()
            .lines()
            .count();
        assert_eq!(spawns_after, 1);

        agy.shutdown().await;
    }

    #[tokio::test]
    async fn acp_create_and_resume_apply_dynamic_effort_and_degrade_on_unsupported() {
        let dir = tempdir().unwrap();
        let script = dir.path().join("dynamic_effort_grok.py");
        let body = r#"import json, sys
sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")

current_model = "grok-4"
current_effort = "low"
efforts = ["low", "medium", "high"]

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def config_opts():
    return [
        {"id": "model", "currentValue": current_model, "options": [{"value": "grok-4"}]},
        {"id": "reasoning_effort", "currentValue": current_effort, "options": [{"value": e} for e in efforts]},
    ]

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    m = msg.get("method")
    rid = msg.get("id")
    params = msg.get("params") or {}
    if m == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": 1}})
    elif m == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "11111111-1111-4111-8111-111111111111"}})
    elif m == "session/close":
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif m == "session/list":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessions": [{"sessionId": "11111111-1111-4111-8111-111111111111", "title": "Grok Worker", "cwd": "/tmp"}]}})
    elif m == "session/resume":
        send({"jsonrpc": "2.0", "id": rid, "result": {"configOptions": config_opts()}})
    elif m == "session/set_config_option":
        if params.get("configId") == "model":
            current_model = params.get("value")
        elif params.get("configId") == "reasoning_effort":
            current_effort = params.get("value")
        send({"jsonrpc": "2.0", "id": rid, "result": {"configOptions": config_opts()}})
    else:
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
"#;
        fs::write(&script, body).unwrap();

        // 1. Create without explicit effort dynamically applies default "high" against Grok thought_levels.
        let grok = AcpRuntimeAdapter::new(
            GrokDialect,
            AcpLaunchConfig::new(
                vec![
                    "python3".into(),
                    script.display().to_string(),
                    "agent".into(),
                ],
                "http://127.0.0.1:9081",
            ),
        )
        .with_effort_resolver(Arc::new(|_| None));
        let created = grok
            .create_session("/tmp", Some("grok-4"), None)
            .await
            .unwrap();
        assert_eq!(created.reasoning_effort.as_deref(), Some("high"));
        grok.close_session(&created.id).await.unwrap();

        // 2. Resume prioritizes stored effort ("medium") over configured ("low") / default ("high").
        let grok_with_cfg = AcpRuntimeAdapter::new(
            GrokDialect,
            AcpLaunchConfig::new(
                vec![
                    "python3".into(),
                    script.display().to_string(),
                    "agent".into(),
                ],
                "http://127.0.0.1:9081",
            ),
        )
        .with_effort_resolver(Arc::new(|_| Some("low".into())));
        let resumed = grok_with_cfg
            .resume_session_info_with_effort(&created.id, "/tmp", Some("medium"))
            .await
            .unwrap();
        assert_eq!(resumed.reasoning_effort.as_deref(), Some("medium"));
        grok_with_cfg.close_session(&created.id).await.unwrap();

        // 3. Unsupported stored effort ("ultra") falls back to configured ("low") and never blocks resume.
        let degraded = grok_with_cfg
            .resume_session_info_with_effort(&created.id, "/tmp", Some("ultra"))
            .await
            .unwrap();
        assert_eq!(degraded.reasoning_effort.as_deref(), Some("low"));
        grok_with_cfg.shutdown().await;
        grok.shutdown().await;
    }
}
