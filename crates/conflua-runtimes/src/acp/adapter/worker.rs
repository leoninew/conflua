use std::collections::{BTreeMap, HashMap};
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
    build_conflua_mcp_server, DeliveryReceipt, ModelInfo, PromptMode, RuntimeError, RuntimeKind,
    RuntimeResult, SessionActivityCallback, SessionInfo, SessionStatus, SubmissionMethod,
};

use super::*;

/// Per-session isolated ACP worker owning a dedicated subprocess (`AcpRpcClient`),
/// open state, working directory, and non-blocking active prompt tracker.
pub(super) struct ManagedAcpSession {
    pub(super) session_id: String,
    pub(super) cwd: String,
    pub(super) runtime: RuntimeKind,
    pub(super) prompt_mode: PromptMode,
    pub(super) allow_busy: bool,
    pub(super) rpc: Arc<AcpRpcClient>,
    pub(super) state: StdMutex<AcpOpenState>,
    pub(super) name: Arc<StdMutex<String>>,
    // Written by ACP `available_commands_update` notifications and asserted in adapter tests.
    #[allow(dead_code)]
    pub(super) available_commands: Arc<StdMutex<Vec<AcpCommandOption>>>,
    pub(super) prompts: Arc<StdMutex<PromptTracker>>,
    pub(super) next_turn_seq: AtomicU64,
    pub(super) activity_cb: Arc<RwLock<Option<SessionActivityCallback>>>,
    pub(super) terminal_event_cb: Arc<RwLock<Option<AcpTerminalEventHandler>>>,
    pub(super) terminal_hub: Option<TerminalHub>,
}

impl ManagedAcpSession {
    pub(super) fn is_alive(&self) -> bool {
        !self.rpc.is_closed()
    }

    pub(super) fn is_busy(&self) -> bool {
        self.prompts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_busy()
    }

    pub(super) fn last_active_prompt_id(&self) -> Option<u64> {
        self.prompts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active
            .iter()
            .copied()
            .max()
    }

    pub(super) fn status(&self) -> SessionStatus {
        if !self.is_alive() {
            SessionStatus::Unavailable
        } else if self.is_busy() {
            SessionStatus::Active
        } else {
            SessionStatus::Idle
        }
    }

    pub(super) fn open_state(&self) -> AcpOpenState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(super) fn set_open_state(&self, next: AcpOpenState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = next;
    }

    pub(super) fn snapshot(&self) -> SessionInfo {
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

    pub(super) async fn submit_prompt(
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

    pub(super) async fn close(&self, close_remote: bool, close_timeout: Duration) {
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

impl<D: AcpDialect + 'static> AcpRuntimeAdapter<D> {
    pub fn new(dialect: D, config: AcpLaunchConfig) -> Self {
        let allow_busy_prompt = dialect.runtime() != RuntimeKind::Grok;
        Self {
            dialect,
            config,
            workers: StdMutex::new(HashMap::new()),
            session_prompt_modes: StdMutex::new(HashMap::new()),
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

    pub(super) fn notify_activity(&self, session_id: &str) {
        invoke_activity(&self.activity_cb, session_id);
    }

    pub(super) async fn session_open_lock(&self, session_id: &str) -> Arc<Mutex<()>> {
        let mut map = self.session_locks.lock().await;
        Arc::clone(
            map.entry(session_id.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    pub(super) fn get_live_worker(&self, session_id: &str) -> Option<Arc<ManagedAcpSession>> {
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

    pub(super) fn invalidate_session_list_cache(&self) {
        if let Ok(mut cache) = self.session_list_cache.lock() {
            cache.clear();
        }
    }

    pub(super) fn session_list_lock_for(&self, key: &Option<String>) -> Arc<Mutex<()>> {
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

    pub(super) fn overlay_live_worker_statuses(
        &self,
        mut sessions: Vec<SessionInfo>,
    ) -> Vec<SessionInfo> {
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

    pub(super) fn cached_session_list(&self, key: &Option<String>) -> Option<Vec<SessionInfo>> {
        let cached = self.session_list_cache.lock().ok().and_then(|map| {
            map.get(key)
                .filter(|entry| entry.fetched_at.elapsed() < ACP_SESSION_LIST_CACHE_TTL)
                .map(|entry| entry.sessions.clone())
        })?;
        Some(self.overlay_live_worker_statuses(cached))
    }

    pub(super) fn close_timeout(&self) -> Duration {
        self.config.timeout.min(Duration::from_secs(5))
    }

    pub(super) async fn spawn_initialized_rpc(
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

    pub(super) async fn allocate_session(&self, working_path: &str) -> RuntimeResult<String> {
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

    pub fn remember_session_prompt_mode(&self, session_id: &str, mode: PromptMode) {
        if let Ok(mut map) = self.session_prompt_modes.lock() {
            map.insert(session_id.to_ascii_lowercase(), mode);
        }
    }

    pub fn prompt_mode_for_session(&self, session_id: &str) -> PromptMode {
        self.session_prompt_modes
            .lock()
            .ok()
            .and_then(|map| map.get(&session_id.to_ascii_lowercase()).copied())
            .unwrap_or_default()
    }

    pub(super) async fn open_worker_locked(
        &self,
        session_id: &str,
        cwd: &str,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
        resume_effort_mode: bool,
        prompt_mode: PromptMode,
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
        let params = self.dialect.build_resume_params(
            session_id,
            cwd,
            &mcp,
            prompt_mode.system_prompt_append(),
        );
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
            prompt_mode,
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

    pub(super) async fn ensure_worker(
        &self,
        session_id: &str,
        cwd: &str,
    ) -> RuntimeResult<Arc<ManagedAcpSession>> {
        self.ensure_worker_with_effort(session_id, cwd, None).await
    }

    pub(super) async fn ensure_worker_with_effort(
        &self,
        session_id: &str,
        cwd: &str,
        preferred_effort: Option<&str>,
    ) -> RuntimeResult<Arc<ManagedAcpSession>> {
        self.ensure_worker_with_options(session_id, cwd, preferred_effort, None)
            .await
    }

    pub(super) async fn ensure_worker_with_options(
        &self,
        session_id: &str,
        cwd: &str,
        preferred_effort: Option<&str>,
        explicit_prompt_mode: Option<PromptMode>,
    ) -> RuntimeResult<Arc<ManagedAcpSession>> {
        if let Some(mode) = explicit_prompt_mode {
            if mode.is_direct() {
                self.remember_session_prompt_mode(session_id, mode);
            }
        }
        if let Some(worker) = self.get_live_worker(session_id) {
            return Ok(worker);
        }
        let lock = self.session_open_lock(session_id).await;
        let _guard = lock.lock().await;
        if let Some(worker) = self.get_live_worker(session_id) {
            return Ok(worker);
        }
        let prompt_mode =
            explicit_prompt_mode.unwrap_or_else(|| self.prompt_mode_for_session(session_id));
        self.open_worker_locked(session_id, cwd, None, preferred_effort, true, prompt_mode)
            .await
    }
}
