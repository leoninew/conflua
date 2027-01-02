use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};

use crate::acp::dialect::{AcpDialect, AcpOpenState};
use crate::process::https_proxy_overrides;
use crate::traits::{
    AgentRuntimeAdapter, BoxFuture, DeliveryReceipt, DeliveryRequest, InterruptResult, ModelInfo,
    PromptMode, RuntimeError, RuntimeKind, RuntimeResult, SessionCreateOptions, SessionInfo,
    SessionStatus,
};

/// Unified ACP terminal activity event callback: `(session_id, event_payload)`.
///
/// `event_payload` carries `kind: "prompt_submitted" | "session_update" | "prompt_finished"`
/// matching `crate::acp::terminal::AcpEventNormalizer::normalize_event`.
use super::*;

impl<D: AcpDialect + 'static> AcpRuntimeAdapter<D> {
    /// Allocate a brand-new ACP session via `session/new`, close the metadata handle,
    /// and immediately open a hosted worker with Conflua MCP, system prompt append,
    /// permission mode, and requested model/reasoning effort.
    pub async fn create_session(
        &self,
        working_path: &str,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        self.create_session_with_options(
            working_path,
            model,
            reasoning_effort,
            SessionCreateOptions::default(),
        )
        .await
    }

    /// Allocate a brand-new ACP session with explicit [`SessionCreateOptions`] (e.g.
    /// `PromptMode::Direct` vs `PromptMode::Collaboration`).
    pub async fn create_session_with_options(
        &self,
        working_path: &str,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
        options: SessionCreateOptions,
    ) -> RuntimeResult<SessionInfo> {
        let session_id = self.allocate_session(working_path).await?;
        let lock = self.session_open_lock(&session_id).await;
        let _guard = lock.lock().await;
        self.remember_session_prompt_mode(&session_id, options.prompt_mode);
        let worker = self
            .open_worker_locked(
                &session_id,
                working_path,
                model,
                reasoning_effort,
                false,
                options.prompt_mode,
            )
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
        self.resume_session_info_with_options(
            session_id,
            cwd,
            preferred_effort,
            SessionCreateOptions::default(),
        )
        .await
    }

    pub async fn resume_session_info_with_options(
        &self,
        session_id: &str,
        cwd: &str,
        preferred_effort: Option<&str>,
        options: SessionCreateOptions,
    ) -> RuntimeResult<SessionInfo> {
        let effective_mode = if options.prompt_mode.is_direct() {
            self.remember_session_prompt_mode(session_id, PromptMode::Direct);
            PromptMode::Direct
        } else {
            self.prompt_mode_for_session(session_id)
        };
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
            .ensure_worker_with_options(
                session_id,
                &resolved_cwd,
                preferred_effort,
                Some(effective_mode),
            )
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

    pub(super) fn state_to_session_info(
        &self,
        session_id: &str,
        state: &AcpOpenState,
    ) -> SessionInfo {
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
            let explicit_mode = request
                .prompt_mode
                .is_direct()
                .then_some(PromptMode::Direct);
            let worker = self
                .ensure_worker_with_options(
                    &request.target_session_id,
                    &request.workspace_path,
                    request.preferred_reasoning_effort.as_deref(),
                    explicit_mode,
                )
                .await?;
            let rendered = if worker.prompt_mode.is_direct() && !request.prompt_mode.is_direct() {
                let mut direct_req = request.clone();
                direct_req.prompt_mode = PromptMode::Direct;
                direct_req.render_text()
            } else {
                request.render_text()
            };
            worker.submit_prompt(rendered, &request.images).await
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

    fn close_session_on_removal<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<()>> {
        Box::pin(async move {
            let removed = {
                let mut map = self.workers.lock().unwrap_or_else(|e| e.into_inner());
                map.remove(session_id).or_else(|| {
                    let key = map
                        .keys()
                        .find(|k| k.eq_ignore_ascii_case(session_id))
                        .cloned()?;
                    map.remove(&key)
                })
            };
            let Some(worker) = removed else {
                return Ok(());
            };
            worker.close(true, self.close_timeout()).await;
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
