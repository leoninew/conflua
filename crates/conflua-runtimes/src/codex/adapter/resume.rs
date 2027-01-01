use serde_json::{json, Value};

use super::*;
use crate::codex::parsing::{
    canonical_session_id_key, is_no_rollout_error, is_thread_not_loaded_error,
    is_unmaterialized_thread_error, model_matches, parse_session, parse_thread_response,
    permission_policy, same_session_id, CODEX_SESSION_MISSING_MESSAGE,
};
use crate::codex::rpc::CodexStdioClient;
use crate::codex::terminal::CodexTerminalBridge;
use crate::traits::{
    PromptMode, RuntimeError, RuntimeResult, SessionCreateOptions, SessionInfo, SessionStatus,
};

impl CodexAdapter {
    pub(super) async fn resume_load(
        &self,
        client: &CodexStdioClient,
        thread_id: &str,
        cwd: &str,
    ) -> RuntimeResult<SessionInfo> {
        let mut params = json!({
            "threadId": thread_id,
            "excludeTurns": true,
        });
        let trimmed_cwd = cwd.trim();
        if !trimmed_cwd.is_empty() {
            let (approval, sandbox) = permission_policy(&self.config.permission);
            params["cwd"] = Value::String(trimmed_cwd.to_string());
            params["approvalPolicy"] = Value::String(approval.to_string());
            params["sandbox"] = Value::String(sandbox.to_string());
        }
        let result = client.call("thread/resume", params).await?;
        let mut info = parse_thread_response(&result, self.config.session_name_max_length, false)?;
        if !same_session_id(&info.id, thread_id) {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Codex session identity mismatch".into(),
            });
        }
        if info.status == SessionStatus::Error {
            self.forget_session(thread_id);
            return Err(RuntimeError::SessionUnavailable {
                runtime: "codex".into(),
                message: "会话状态异常，无法恢复".into(),
            });
        }
        if !info.status.is_usable() {
            self.forget_session(thread_id);
            return Err(RuntimeError::SessionUnavailable {
                runtime: "codex".into(),
                message: "Codex 拒绝恢复该会话".into(),
            });
        }
        info.id = canonical_session_id_key(thread_id);
        self.remember_session(&info);
        self.mark_subscribed(&info.id);
        Ok(info)
    }

    /// Ensure the persistent Codex app-server client is subscribed to notifications for a loaded
    /// thread without forcing unloaded threads to resume, matching Python `resume.ensure_subscribed`
    /// with `resume_unloaded=False`.
    pub async fn ensure_thread_subscribed(&self, thread_id: &str) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        let summary = self.read_thread(thread_id).await?;
        if !same_session_id(&summary.id, thread_id) {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Codex session identity mismatch".into(),
            });
        }
        if summary.archived || summary.status == SessionStatus::Error {
            self.clear_subscribed(thread_id);
            return Ok(summary);
        }
        if summary.is_usable() {
            if self.is_subscribed(thread_id) {
                return Ok(summary);
            }
            match client
                .call(
                    "thread/resume",
                    json!({
                        "threadId": thread_id,
                        "excludeTurns": true,
                    }),
                )
                .await
            {
                Ok(resumed) => {
                    self.mark_subscribed(thread_id);
                    if let Ok(parsed) =
                        parse_thread_response(&resumed, self.config.session_name_max_length, false)
                    {
                        if same_session_id(&parsed.id, thread_id) {
                            self.remember_session(&parsed);
                            return Ok(parsed);
                        }
                    }
                    return Ok(summary);
                }
                Err(err @ RuntimeError::RpcRejected { .. }) => {
                    tracing::warn!(
                        thread_id,
                        reason = %err,
                        "Codex rejected subscription thread/resume for loaded session"
                    );
                    return Ok(summary);
                }
                Err(err) => return Err(err),
            }
        }
        self.clear_subscribed(thread_id);
        Ok(summary)
    }

    /// Read recent turns from `thread/turns/list` (newest-first, reversed to chronological order)
    /// for terminal stream backfill, returning an empty list for unmaterialized/missing/unloaded
    /// threads, matching Python `sessions.read_stream_backfill`.
    pub async fn read_stream_backfill(
        &self,
        thread_id: &str,
        turn_limit: usize,
    ) -> RuntimeResult<Vec<Value>> {
        if !self.is_subscribed(thread_id) {
            match self.ensure_thread_subscribed(thread_id).await {
                Ok(_) => {}
                Err(RuntimeError::SessionUnavailable { .. }) => return Ok(Vec::new()),
                Err(ref err)
                    if is_no_rollout_error(err)
                        || is_unmaterialized_thread_error(err)
                        || is_thread_not_loaded_error(err, thread_id) =>
                {
                    return Ok(Vec::new());
                }
                Err(err) => return Err(err),
            }
        }
        if turn_limit == 0 {
            return Ok(Vec::new());
        }
        let client = self.ensure_client().await?;
        let page = match client
            .call(
                "thread/turns/list",
                json!({
                    "threadId": thread_id,
                    "limit": turn_limit,
                    "sortDirection": "desc",
                    "itemsView": "full",
                }),
            )
            .await
        {
            Ok(val) => val,
            Err(ref err)
                if is_no_rollout_error(err)
                    || is_unmaterialized_thread_error(err)
                    || is_thread_not_loaded_error(err, thread_id) =>
            {
                return Ok(Vec::new());
            }
            Err(err) => return Err(err),
        };
        let Some(data) = page.get("data").and_then(Value::as_array) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex terminal history page".into(),
            });
        };
        let turns = data
            .iter()
            .take(turn_limit)
            .rev()
            .filter(|turn| turn.is_object())
            .cloned()
            .collect();
        Ok(turns)
    }

    /// Ensure the persistent Codex client is subscribed to notifications for `thread_id` and
    /// backfill up to the 3 most recent turns into `bridge` when empty. If the shared Codex client
    /// is not yet running or backfill RPC fails, logs a warning and degrades gracefully (`Ok(())`)
    /// without cold-starting Codex or closing the WebSocket stream (matching Python `ensure_stream_ready`).
    pub async fn ensure_stream_ready(
        &self,
        thread_id: &str,
        bridge: &CodexTerminalBridge,
    ) -> RuntimeResult<()> {
        let client_running = {
            let guard = self.client.lock().await;
            guard.as_ref().is_some_and(|c| !c.is_closed())
        };
        if !client_running {
            tracing::warn!(
                thread_id,
                "Codex shared client is not running; skipping terminal stream backfill"
            );
            return Ok(());
        }
        let turn_limit = if bridge.has_buffer(thread_id) { 0 } else { 3 };
        match self.read_stream_backfill(thread_id, turn_limit).await {
            Ok(turns) => {
                if !turns.is_empty() {
                    bridge.seed_backfill(thread_id, &turns);
                }
            }
            Err(err) => {
                tracing::warn!(
                    thread_id,
                    error = %err,
                    "Codex terminal backfill failed; degrading gracefully"
                );
            }
        }
        Ok(())
    }

    pub(super) async fn unarchive_and_load(
        &self,
        client: &CodexStdioClient,
        thread_id: &str,
        cwd: &str,
    ) -> RuntimeResult<SessionInfo> {
        self.forget_session(thread_id);
        let result = client
            .call("thread/unarchive", json!({ "threadId": thread_id }))
            .await?;
        let info = if let Some(raw_thread) = result.get("thread") {
            if raw_thread.is_object() {
                parse_session(raw_thread, self.config.session_name_max_length, false)?
            } else {
                Self::read_thread_raw(client, thread_id, self.config.session_name_max_length)
                    .await?
            }
        } else {
            Self::read_thread_raw(client, thread_id, self.config.session_name_max_length).await?
        };
        if !same_session_id(&info.id, thread_id) {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "无法核验会话身份".into(),
            });
        }
        if info.status == SessionStatus::Error {
            self.forget_session(thread_id);
            return Err(RuntimeError::SessionUnavailable {
                runtime: "codex".into(),
                message: "会话已取消归档，但当前状态异常，无法恢复".into(),
            });
        }
        self.resume_load(client, thread_id, cwd).await
    }

    /// Best-effort alignment of reasoning effort after `thread/resume` succeeds.
    /// Never fails resume when the runtime rejects or does not support the target effort.
    pub(super) async fn align_effort_after_resume(
        &self,
        client: &CodexStdioClient,
        mut info: SessionInfo,
        stored_effort: Option<&str>,
    ) -> SessionInfo {
        let configured = self
            .effort_resolver
            .as_ref()
            .and_then(|f| f(info.model.as_deref()));
        let has_stored = stored_effort.is_some_and(|s| !s.trim().is_empty());
        if !has_stored && self.effort_resolver.is_none() {
            return info;
        }
        let supported = if info.model.is_some() {
            let mut models = self
                .list_models_for_provider(Some(&info.provider))
                .await
                .unwrap_or_default();
            if models.is_empty() {
                models = self
                    .list_models_for_provider(None)
                    .await
                    .unwrap_or_default();
            }
            models
                .into_iter()
                .find(|m| model_matches(&m.model_id, &info))
                .map(|m| m.supported_reasoning_efforts)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let target = conflua_domain::preferences::resolve_resume_reasoning_effort(
            stored_effort,
            configured.as_deref(),
            &supported,
        );
        let Some(eff) = target else {
            return info;
        };
        if info.reasoning_effort.as_deref() == Some(eff.as_str()) {
            return info;
        }
        let update_res = match client
            .call(
                "thread/settings/update",
                json!({ "threadId": info.id, "effort": eff }),
            )
            .await
        {
            Ok(val) => Ok(val),
            Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                client
                    .call(
                        "thread/setModel",
                        json!({ "threadId": info.id, "reasoningEffort": eff }),
                    )
                    .await
            }
            Err(err) => Err(err),
        };
        match update_res {
            Ok(_) => {
                info.reasoning_effort = Some(eff);
                self.remember_session(&info);
            }
            Err(err) => {
                tracing::warn!(
                    session_id = %info.id,
                    effort = %eff,
                    error = %err,
                    "failed to restore reasoning effort on Codex resume; continuing"
                );
            }
        }
        info
    }

    pub async fn resume_thread_with_effort(
        &self,
        thread_id: &str,
        cwd: &str,
        stored_effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        let info = self.resume_thread(thread_id, cwd).await?;
        let client = self.ensure_client().await?;
        Ok(self
            .align_effort_after_resume(&client, info, stored_effort)
            .await)
    }

    pub async fn resume_thread_structured_with_effort(
        &self,
        thread_id: &str,
        cwd: &str,
        stored_effort: Option<&str>,
    ) -> Result<SessionInfo, CodexResumeError> {
        self.resume_thread_structured_with_options(
            thread_id,
            cwd,
            stored_effort,
            SessionCreateOptions::default(),
        )
        .await
    }

    pub async fn resume_thread_structured_with_options(
        &self,
        thread_id: &str,
        cwd: &str,
        stored_effort: Option<&str>,
        options: SessionCreateOptions,
    ) -> Result<SessionInfo, CodexResumeError> {
        if options.prompt_mode.is_direct() {
            self.remember_session_prompt_mode(thread_id, PromptMode::Direct);
        }
        let info = self.resume_thread_structured(thread_id, cwd).await?;
        let Ok(client) = self.ensure_client().await else {
            return Ok(info);
        };
        Ok(self
            .align_effort_after_resume(&client, info, stored_effort)
            .await)
    }

    /// Resume an existing Codex thread, transparently unarchiving archived threads and handling
    /// loaded empty threads without persisted rollouts, matching Python `resume.resume_session`.
    pub async fn resume_thread(&self, thread_id: &str, cwd: &str) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        match Self::read_thread_raw(&client, thread_id, self.config.session_name_max_length).await {
            Ok(mut info) => {
                if !same_session_id(&info.id, thread_id) {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "无法核验会话身份".into(),
                    });
                }
                if info.status == SessionStatus::Error {
                    self.forget_session(thread_id);
                    return Err(RuntimeError::SessionUnavailable {
                        runtime: "codex".into(),
                        message: "会话状态异常，无法恢复".into(),
                    });
                }
                if info.status.is_usable() {
                    match self.resume_load(&client, thread_id, cwd).await {
                        Ok(resumed) => return Ok(resumed),
                        Err(err)
                            if matches!(
                                err,
                                RuntimeError::RpcRejected { .. }
                                    | RuntimeError::SessionUnavailable { .. }
                            ) =>
                        {
                            if Self::has_thread_history(&client, thread_id, None, true)
                                .await
                                .unwrap_or(false)
                            {
                                return self.unarchive_and_load(&client, thread_id, cwd).await;
                            }
                            if is_no_rollout_error(&err)
                                && Self::has_loaded_thread(&client, thread_id)
                                    .await
                                    .unwrap_or(false)
                            {
                                info.id = canonical_session_id_key(thread_id);
                                self.remember_session(&info);
                                return Ok(info);
                            }
                            return Err(err);
                        }
                        Err(err) => return Err(err),
                    }
                }
                if Self::has_thread_history(&client, thread_id, None, true).await? {
                    return self.unarchive_and_load(&client, thread_id, cwd).await;
                }
                self.resume_load(&client, thread_id, cwd).await
            }
            Err(read_err) if matches!(read_err, RuntimeError::RpcRejected { .. }) => {
                if Self::has_thread_history(&client, thread_id, None, true).await? {
                    return self.unarchive_and_load(&client, thread_id, cwd).await;
                }
                if is_no_rollout_error(&read_err)
                    && Self::has_loaded_thread(&client, thread_id)
                        .await
                        .unwrap_or(false)
                {
                    let fallback = self.fallback_loaded_session(thread_id);
                    self.remember_session(&fallback);
                    return Ok(fallback);
                }
                if !Self::has_thread_history(&client, thread_id, None, false).await? {
                    self.forget_session(thread_id);
                    return Err(RuntimeError::SessionUnavailable {
                        runtime: "codex".into(),
                        message: format!(
                            "no rollout found for thread id {thread_id}: {CODEX_SESSION_MISSING_MESSAGE}"
                        ),
                    });
                }
                self.resume_load(&client, thread_id, cwd).await
            }
            Err(err) => Err(err),
        }
    }

    pub(super) async fn unarchive_and_load_structured(
        &self,
        client: &CodexStdioClient,
        thread_id: &str,
        cwd: &str,
    ) -> Result<SessionInfo, CodexResumeError> {
        self.forget_session(thread_id);
        let result = match client
            .call("thread/unarchive", json!({ "threadId": thread_id }))
            .await
        {
            Ok(v) => v,
            Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                return Err(CodexResumeError {
                    code: "session_resume_unarchive_unsupported",
                    message: "当前 Codex 版本不支持取消归档会话".into(),
                    is_conflict: true,
                    outcome: Some("rejected"),
                    phase: "thread_unarchive",
                    session_id: thread_id.to_string(),
                    recovery: None,
                    unarchived: false,
                });
            }
            Err(RuntimeError::RpcRejected { .. }) => {
                return Err(CodexResumeError {
                    code: "session_resume_rejected",
                    message: "Codex 拒绝取消归档该会话".into(),
                    is_conflict: true,
                    outcome: Some("rejected"),
                    phase: "thread_unarchive",
                    session_id: thread_id.to_string(),
                    recovery: None,
                    unarchived: false,
                });
            }
            Err(_) => {
                return Err(CodexResumeError {
                    code: "session_resume_unknown",
                    message: "恢复会话结果待确认，请先刷新核查状态".into(),
                    is_conflict: false,
                    outcome: Some("unknown"),
                    phase: "thread_unarchive",
                    session_id: thread_id.to_string(),
                    recovery: Some("refresh_session"),
                    unarchived: false,
                });
            }
        };
        let info = if let Some(raw_thread) = result.get("thread").filter(|v| v.is_object()) {
            parse_session(raw_thread, self.config.session_name_max_length, false)
        } else {
            Self::read_thread_raw(client, thread_id, self.config.session_name_max_length).await
        }
        .map_err(|_| CodexResumeError {
            code: "session_resume_unknown",
            message: "会话已取消归档，但恢复结果待确认，请先刷新核查".into(),
            is_conflict: false,
            outcome: Some("unknown"),
            phase: "session_state_check",
            session_id: thread_id.to_string(),
            recovery: Some("refresh_session"),
            unarchived: true,
        })?;
        if !same_session_id(&info.id, thread_id) {
            return Err(CodexResumeError {
                code: "session_identity_mismatch",
                message: "无法核验会话身份".into(),
                is_conflict: false,
                outcome: Some("partial"),
                phase: "session_state_check",
                session_id: thread_id.to_string(),
                recovery: Some("refresh_session"),
                unarchived: true,
            });
        }
        if info.status == SessionStatus::Error {
            self.forget_session(thread_id);
            return Err(CodexResumeError {
                code: "session_error",
                message: "会话已取消归档，但当前状态异常，无法恢复".into(),
                is_conflict: true,
                outcome: Some("partial"),
                phase: "session_state_check",
                session_id: thread_id.to_string(),
                recovery: Some("refresh_session"),
                unarchived: true,
            });
        }
        self.resume_load_structured(client, thread_id, cwd, true)
            .await
    }

    /// Structured variant of [`Self::resume_thread`] returning full Python-aligned recovery
    /// metadata (`code`, `outcome`, `phase`, `session_id`, `recovery`, `unarchived`).
    pub async fn resume_thread_structured(
        &self,
        thread_id: &str,
        cwd: &str,
    ) -> Result<SessionInfo, CodexResumeError> {
        let client = match self.ensure_client().await {
            Ok(c) => c,
            Err(RuntimeError::Configuration { .. } | RuntimeError::Process { .. }) => {
                return Err(CodexResumeError {
                    code: "codex_daemon_unavailable",
                    message: "Codex 共享 daemon 启动配置不可用".into(),
                    is_conflict: false,
                    outcome: None,
                    phase: "connect",
                    session_id: thread_id.to_string(),
                    recovery: None,
                    unarchived: false,
                });
            }
            Err(_) => {
                return Err(CodexResumeError {
                    code: "codex_daemon_unavailable",
                    message: "Codex 共享 daemon 不可用".into(),
                    is_conflict: false,
                    outcome: None,
                    phase: "connect",
                    session_id: thread_id.to_string(),
                    recovery: None,
                    unarchived: false,
                });
            }
        };

        match Self::read_thread_raw(&client, thread_id, self.config.session_name_max_length).await {
            Ok(mut info) => {
                if !same_session_id(&info.id, thread_id) {
                    return Err(CodexResumeError {
                        code: "session_identity_mismatch",
                        message: "无法核验会话身份".into(),
                        is_conflict: false,
                        outcome: None,
                        phase: "thread_read",
                        session_id: thread_id.to_string(),
                        recovery: None,
                        unarchived: false,
                    });
                }
                if info.status == SessionStatus::Error {
                    self.forget_session(thread_id);
                    return Err(CodexResumeError {
                        code: "session_error",
                        message: "会话状态异常，无法恢复".into(),
                        is_conflict: true,
                        outcome: Some("rejected"),
                        phase: "session_state_check",
                        session_id: thread_id.to_string(),
                        recovery: None,
                        unarchived: false,
                    });
                }
                if info.status.is_usable() {
                    match self
                        .resume_load_structured(&client, thread_id, cwd, false)
                        .await
                    {
                        Ok(resumed) => return Ok(resumed),
                        Err(err) if err.code == "session_resume_rejected" => {
                            if Self::has_thread_history(&client, thread_id, None, true)
                                .await
                                .unwrap_or(false)
                            {
                                return self
                                    .unarchive_and_load_structured(&client, thread_id, cwd)
                                    .await;
                            }
                            if Self::has_loaded_thread(&client, thread_id)
                                .await
                                .unwrap_or(false)
                                && !Self::has_thread_history(&client, thread_id, None, false)
                                    .await
                                    .unwrap_or(true)
                            {
                                info.id = canonical_session_id_key(thread_id);
                                self.remember_session(&info);
                                return Ok(info);
                            }
                            return Err(err);
                        }
                        Err(err) => return Err(err),
                    }
                }
                match Self::has_thread_history(&client, thread_id, None, true).await {
                    Ok(true) => {
                        self.unarchive_and_load_structured(&client, thread_id, cwd)
                            .await
                    }
                    Ok(false) => {
                        self.resume_load_structured(&client, thread_id, cwd, false)
                            .await
                    }
                    Err(_) => Err(CodexResumeError {
                        code: "session_resume_unknown",
                        message: "恢复会话结果待确认，请先刷新核查状态".into(),
                        is_conflict: false,
                        outcome: Some("unknown"),
                        phase: "thread_history",
                        session_id: thread_id.to_string(),
                        recovery: Some("refresh_session"),
                        unarchived: false,
                    }),
                }
            }
            Err(read_err) if matches!(read_err, RuntimeError::RpcRejected { .. }) => {
                match Self::has_thread_history(&client, thread_id, None, true).await {
                    Ok(true) => {
                        return self
                            .unarchive_and_load_structured(&client, thread_id, cwd)
                            .await;
                    }
                    Ok(false) => {}
                    Err(_) => {
                        return Err(CodexResumeError {
                            code: "session_resume_unknown",
                            message: "恢复会话结果待确认，请先刷新核查状态".into(),
                            is_conflict: false,
                            outcome: Some("unknown"),
                            phase: "thread_history",
                            session_id: thread_id.to_string(),
                            recovery: Some("refresh_session"),
                            unarchived: false,
                        });
                    }
                }
                if is_no_rollout_error(&read_err)
                    && Self::has_loaded_thread(&client, thread_id)
                        .await
                        .unwrap_or(false)
                {
                    let fallback = self.fallback_loaded_session(thread_id);
                    self.remember_session(&fallback);
                    return Ok(fallback);
                }
                match Self::has_thread_history(&client, thread_id, None, false).await {
                    Ok(false) => {
                        self.forget_session(thread_id);
                        Err(CodexResumeError {
                            code: "session_not_found",
                            message: CODEX_SESSION_MISSING_MESSAGE.into(),
                            is_conflict: true,
                            outcome: Some("rejected"),
                            phase: "thread_history",
                            session_id: thread_id.to_string(),
                            recovery: None,
                            unarchived: false,
                        })
                    }
                    Ok(true) => {
                        self.resume_load_structured(&client, thread_id, cwd, false)
                            .await
                    }
                    Err(_) => Err(CodexResumeError {
                        code: "session_resume_unknown",
                        message: "恢复会话结果待确认，请先刷新核查状态".into(),
                        is_conflict: false,
                        outcome: Some("unknown"),
                        phase: "thread_history",
                        session_id: thread_id.to_string(),
                        recovery: Some("refresh_session"),
                        unarchived: false,
                    }),
                }
            }
            Err(_) => Err(CodexResumeError {
                code: "session_resume_unknown",
                message: "恢复会话结果待确认，请先刷新核查状态".into(),
                is_conflict: false,
                outcome: Some("unknown"),
                phase: "thread_read",
                session_id: thread_id.to_string(),
                recovery: Some("refresh_session"),
                unarchived: false,
            }),
        }
    }

    pub(super) async fn resume_load_structured(
        &self,
        client: &CodexStdioClient,
        thread_id: &str,
        cwd: &str,
        unarchived: bool,
    ) -> Result<SessionInfo, CodexResumeError> {
        let mut params = json!({
            "threadId": thread_id,
            "excludeTurns": true,
        });
        let trimmed_cwd = cwd.trim();
        if !trimmed_cwd.is_empty() {
            let (approval, sandbox) = permission_policy(&self.config.permission);
            params["cwd"] = Value::String(trimmed_cwd.to_string());
            params["approvalPolicy"] = Value::String(approval.to_string());
            params["sandbox"] = Value::String(sandbox.to_string());
        }
        let result = match client.call("thread/resume", params).await {
            Ok(v) => v,
            Err(RuntimeError::RpcRejected { .. }) => {
                self.clear_subscribed(thread_id);
                return Err(CodexResumeError {
                    code: "session_resume_rejected",
                    message: if unarchived {
                        "会话已取消归档，但 Codex 拒绝加载该会话".into()
                    } else {
                        "Codex 拒绝恢复该会话".into()
                    },
                    is_conflict: true,
                    outcome: Some(if unarchived { "partial" } else { "rejected" }),
                    phase: "thread_resume",
                    session_id: thread_id.to_string(),
                    recovery: unarchived.then_some("refresh_session"),
                    unarchived,
                });
            }
            Err(_) => {
                self.clear_subscribed(thread_id);
                return Err(CodexResumeError {
                    code: "session_resume_unknown",
                    message: if unarchived {
                        "会话已取消归档，但恢复结果待确认，请先刷新核查".into()
                    } else {
                        "恢复会话结果待确认，请先刷新核查状态".into()
                    },
                    is_conflict: false,
                    outcome: Some("unknown"),
                    phase: "thread_resume",
                    session_id: thread_id.to_string(),
                    recovery: Some("refresh_session"),
                    unarchived,
                });
            }
        };
        let mut info = parse_thread_response(&result, self.config.session_name_max_length, false)
            .map_err(|_| {
            self.clear_subscribed(thread_id);
            CodexResumeError {
                code: "session_resume_unknown",
                message: if unarchived {
                    "会话已取消归档，但恢复结果待确认，请先刷新核查".into()
                } else {
                    "恢复会话结果待确认，请先刷新核查状态".into()
                },
                is_conflict: false,
                outcome: Some("unknown"),
                phase: "thread_resume",
                session_id: thread_id.to_string(),
                recovery: Some("refresh_session"),
                unarchived,
            }
        })?;
        if !same_session_id(&info.id, thread_id) {
            self.clear_subscribed(thread_id);
            return Err(CodexResumeError {
                code: "session_identity_mismatch",
                message: "无法核验会话身份".into(),
                is_conflict: false,
                outcome: unarchived.then_some("partial"),
                phase: "thread_resume",
                session_id: thread_id.to_string(),
                recovery: unarchived.then_some("refresh_session"),
                unarchived,
            });
        }
        if info.status == SessionStatus::Error {
            self.forget_session(thread_id);
            return Err(CodexResumeError {
                code: "session_error",
                message: if unarchived {
                    "会话已取消归档，但当前状态异常，无法恢复".into()
                } else {
                    "会话状态异常，无法恢复".into()
                },
                is_conflict: true,
                outcome: Some(if unarchived { "partial" } else { "rejected" }),
                phase: "thread_resume",
                session_id: thread_id.to_string(),
                recovery: unarchived.then_some("refresh_session"),
                unarchived,
            });
        }
        if !matches!(info.status, SessionStatus::Idle | SessionStatus::Active) {
            self.forget_session(thread_id);
            return Err(CodexResumeError {
                code: "session_resume_rejected",
                message: if unarchived {
                    "会话已取消归档，但 Codex 拒绝加载该会话".into()
                } else {
                    "Codex 拒绝恢复该会话".into()
                },
                is_conflict: true,
                outcome: Some(if unarchived { "partial" } else { "rejected" }),
                phase: "thread_resume",
                session_id: thread_id.to_string(),
                recovery: unarchived.then_some("refresh_session"),
                unarchived,
            });
        }
        info.id = canonical_session_id_key(thread_id);
        self.remember_session(&info);
        self.mark_subscribed(&info.id);
        Ok(info)
    }
}
