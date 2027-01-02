use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::claude::ClaudeError;
use crate::codex::{CodexInputPage, CodexQueueHead, CodexQueuePage};
use crate::traits::{
    AgentRuntimeAdapter, CatalogIssue, DeliveryReceipt, DeliveryRequest, InterruptResult,
    McpServerOption, McpToolOption, PromptMode, RuntimeError, RuntimeKind, RuntimeResult,
    SessionCreateOptions, SessionInfo, SessionStatus,
};

use super::*;

impl RuntimeManager {
    pub async fn create_session(
        &self,
        kind: RuntimeKind,
        working_path: &str,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        self.create_session_with_options(
            kind,
            working_path,
            model,
            effort,
            SessionCreateOptions::default(),
        )
        .await
    }

    pub async fn create_session_with_options(
        &self,
        kind: RuntimeKind,
        working_path: &str,
        model: Option<&str>,
        effort: Option<&str>,
        options: SessionCreateOptions,
    ) -> RuntimeResult<SessionInfo> {
        let mut eff_model = model
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let mut eff_effort = effort
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        if eff_model.is_none() || eff_effort.is_none() {
            let include_all = eff_model.is_some();
            if let Ok(selectable) = self.list_session_model_options(kind, include_all).await {
                let (rm, re) = self.resolve_default_model_and_effort(
                    kind,
                    eff_model.as_deref(),
                    eff_effort.as_deref(),
                    &selectable,
                );
                if eff_model.is_none() {
                    eff_model = rm;
                }
                if eff_effort.is_none() {
                    eff_effort = re;
                }
            } else if eff_effort.is_none() {
                eff_effort = self.effort_resolver_for(kind)(eff_model.as_deref());
            }
        }
        let cached = self.snapshot_adapters();
        let info = match kind {
            RuntimeKind::Claude => {
                let created = cached
                    .claude
                    .create_session_with_options(
                        working_path,
                        eff_model
                            .clone()
                            .unwrap_or_else(|| "claude-sonnet-4-5".to_string()),
                        eff_effort.clone(),
                        options.clone(),
                    )
                    .await
                    .map_err(|e| RuntimeError::Process {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                SessionInfo {
                    id: created.id,
                    runtime: RuntimeKind::Claude,
                    provider: "claude".into(),
                    name: created.name,
                    status: SessionStatus::Idle,
                    archived: false,
                    model: created.model,
                    reasoning_effort: created.reasoning_effort.or(eff_effort),
                    cwd: created.cwd,
                    updated_at: None,
                    extra: Value::Null,
                }
            }
            RuntimeKind::Codex => {
                cached
                    .codex
                    .create_session_with_options(
                        working_path,
                        eff_model.as_deref(),
                        eff_effort.as_deref(),
                        options.clone(),
                    )
                    .await?
            }
            RuntimeKind::Antigravity => {
                cached
                    .agy
                    .create_session_with_options(
                        working_path,
                        eff_model.as_deref(),
                        eff_effort.as_deref(),
                        options.clone(),
                    )
                    .await?
            }
            RuntimeKind::Grok => {
                cached
                    .grok
                    .create_session_with_options(
                        working_path,
                        eff_model.as_deref(),
                        eff_effort.as_deref(),
                        options.clone(),
                    )
                    .await?
            }
        };
        self.remember_session_runtime(&info.id, kind);
        self.remember_session_prompt_mode(&info.id, options.prompt_mode);
        Ok(info)
    }

    pub async fn inspect_session_presence(
        &self,
        kind: RuntimeKind,
        session_id: &str,
    ) -> (SessionStatus, String) {
        let cached = self.snapshot_adapters();
        match kind {
            RuntimeKind::Antigravity => cached.agy.session_presence(session_id),
            RuntimeKind::Grok => cached.grok.session_presence(session_id),
            RuntimeKind::Claude => {
                let is_live = cached
                    .claude
                    .active_worker_session_ids()
                    .iter()
                    .any(|id| id == session_id);
                if !is_live {
                    return (
                        SessionStatus::Unavailable,
                        "Claude Code 会话离线；可恢复会话或发送消息建立托管连接".into(),
                    );
                }
                match cached.claude.find_session(session_id) {
                    Some(info) if info.status == "active" => (
                        SessionStatus::Active,
                        "Claude Code 会话忙碌，消息将在当前轮次结束后投递".into(),
                    ),
                    Some(info) if info.status == "idle" => {
                        (SessionStatus::Idle, "Claude Code 会话空闲".into())
                    }
                    _ => (
                        SessionStatus::Unavailable,
                        "Claude Code 会话离线；可恢复会话或发送消息建立托管连接".into(),
                    ),
                }
            }
            RuntimeKind::Codex => match cached.codex.read_thread(session_id).await {
                Ok(info) if info.status == SessionStatus::Active => (
                    SessionStatus::Active,
                    "共享 Codex 会话忙碌，消息可排队".into(),
                ),
                Ok(info) if info.status == SessionStatus::Idle => {
                    (SessionStatus::Idle, "共享 Codex 会话空闲".into())
                }
                _ => (SessionStatus::Unavailable, "共享 Codex 会话离线".into()),
            },
        }
    }

    pub async fn prepare_terminal(&self, kind: RuntimeKind, session_id: &str) -> RuntimeResult<()> {
        if kind != RuntimeKind::Codex {
            return Ok(());
        }
        let cached = self.snapshot_adapters();
        cached
            .codex
            .ensure_stream_ready(session_id, &self.codex_terminal_bridge)
            .await
    }

    pub async fn deliver(&self, request: &DeliveryRequest) -> RuntimeResult<DeliveryReceipt> {
        let kind = self.runtime_for_session(&request.target_session_id);
        let cached = self.snapshot_adapters();
        self.sync_prompt_mode_to_adapters(&cached, &request.target_session_id);
        let effective_mode = if request.prompt_mode.is_direct() {
            PromptMode::Direct
        } else {
            self.prompt_mode_for_session(&request.target_session_id)
        };
        let mut owned_request;
        let effective_request = if effective_mode.is_direct() && !request.prompt_mode.is_direct() {
            owned_request = request.clone();
            owned_request.prompt_mode = PromptMode::Direct;
            &owned_request
        } else {
            request
        };

        match kind {
            RuntimeKind::Codex => {
                // Real Codex turn/item/plan/error events stream via `CodexTerminalBridge`
                // notifications and `ensure_stream_ready` backfill; never fabricate synthetic
                // `TurnStarted`/`TurnFinished` on queue/steer submission.
                if effective_mode.is_direct() {
                    cached.codex.remember_session_prompt_mode(
                        &request.target_session_id,
                        PromptMode::Direct,
                    );
                }
                cached.codex.deliver(effective_request).await
            }
            RuntimeKind::Antigravity | RuntimeKind::Grok => {
                // `ManagedAcpSession::submit_prompt` routes `prompt_submitted`, `session_update`,
                // and `prompt_finished` (including send failures and disconnect) through
                // `AcpEventNormalizer` under one unified `turn_id`.
                match kind {
                    RuntimeKind::Antigravity => cached.agy.deliver(effective_request).await,
                    _ => cached.grok.deliver(effective_request).await,
                }
            }
            RuntimeKind::Claude => {
                let explicit_mode = effective_mode.is_direct().then_some(PromptMode::Direct);
                let worker = cached
                    .claude
                    .ensure_worker_with_mode(
                        &effective_request.target_session_id,
                        Some(&effective_request.workspace_path),
                        None,
                        effective_request.preferred_reasoning_effort.clone(),
                        explicit_mode,
                    )
                    .await
                    .map_err(|e| RuntimeError::SessionUnavailable {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                let mut blocks =
                    vec![json!({ "type": "text", "text": effective_request.render_text() })];
                for image in &request.images {
                    if let Some(encoded) = crate::traits::read_image_base64_async(&image.path).await
                    {
                        blocks.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": image.media_type,
                                "data": encoded,
                            },
                        }));
                    }
                }
                match worker.submit(blocks).await {
                    Ok((turn_id, done_rx)) => {
                        self.notify_activity(&request.target_session_id);
                        let sid = request.target_session_id.clone();
                        let activity_ref = Arc::clone(&self.activity_cb);
                        let tid_bg = turn_id.clone();
                        tokio::spawn(async move {
                            // `ManagedClaudeSession` guarantees that both normal `"result"` frames
                            // and mid-turn disconnects emit canonical `"result"` events through
                            // `ClaudeEventNormalizer` under the exact active `claude-turn-N` ID.
                            let aborted = done_rx.await.unwrap_or(true);
                            tracing::debug!(
                                session_id = %sid,
                                turn_id = %tid_bg,
                                aborted,
                                "Claude background turn finished"
                            );
                            let cb = activity_ref.read().ok().and_then(|g| g.clone());
                            if let Some(callback) = cb {
                                callback(&sid);
                            }
                        });
                        Ok(DeliveryReceipt {
                            submission_id: turn_id,
                            method: crate::traits::SubmissionMethod::Prompt,
                            raw: Value::Null,
                        })
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let is_busy_deferred = worker.is_alive()
                            && matches!(
                                &e,
                                crate::claude::ClaudeError::Rejected(reason)
                                    if reason.contains("空闲")
                                        || reason.contains("等待")
                                        || reason.to_ascii_lowercase().contains("busy")
                            );
                        if is_busy_deferred {
                            return Err(RuntimeError::DeliveryDeferred {
                                runtime: "claude".into(),
                                message: msg,
                            });
                        }
                        let err = if worker.is_alive() {
                            RuntimeError::DeliveryRejected {
                                runtime: "claude".into(),
                                message: msg,
                            }
                        } else {
                            RuntimeError::SessionUnavailable {
                                runtime: "claude".into(),
                                message: msg,
                            }
                        };
                        Err(err)
                    }
                }
            }
        }
    }

    pub async fn interrupt(&self, session_id: &str) -> RuntimeResult<InterruptResult> {
        let kind = self.runtime_for_session(session_id);
        let cached = self.snapshot_adapters();
        match kind {
            RuntimeKind::Codex => cached.codex.interrupt(session_id).await,
            RuntimeKind::Antigravity => cached.agy.interrupt(session_id).await,
            RuntimeKind::Grok => cached.grok.interrupt(session_id).await,
            RuntimeKind::Claude => {
                let r = cached
                    .claude
                    .interrupt(session_id)
                    .await
                    .map_err(|e| match e {
                        ClaudeError::Rejected(msg) => RuntimeError::RpcRejected {
                            runtime: "claude".into(),
                            code: -32000,
                            message: msg,
                            data: Some(json!({ "confluaCode": "session_interrupt_rejected" })),
                        },
                        ClaudeError::Timeout(msg) | ClaudeError::Disconnected(msg) => {
                            RuntimeError::SubmissionUnknown {
                                runtime: "claude".into(),
                                method: "interrupt".into(),
                                message: msg,
                            }
                        }
                        other => RuntimeError::Disconnected {
                            runtime: "claude".into(),
                            message: other.to_string(),
                        },
                    })?;
                Ok(InterruptResult {
                    session_id: session_id.to_string(),
                    interrupted: r.status != "not_running",
                    detail: r.turn_id,
                })
            }
        }
    }

    #[allow(clippy::result_large_err)]
    pub async fn resume_session_detailed(
        &self,
        session_id: &str,
        cwd: &str,
    ) -> Result<SessionInfo, SessionResumeError> {
        self.resume_session_detailed_with_effort(session_id, cwd, None)
            .await
    }

    #[allow(clippy::result_large_err)]
    pub async fn resume_session_detailed_with_effort(
        &self,
        session_id: &str,
        cwd: &str,
        stored_reasoning_effort: Option<&str>,
    ) -> Result<SessionInfo, SessionResumeError> {
        self.resume_session_detailed_with_options(
            session_id,
            cwd,
            stored_reasoning_effort,
            SessionCreateOptions::default(),
        )
        .await
    }

    #[allow(clippy::result_large_err)]
    pub async fn resume_session_detailed_with_options(
        &self,
        session_id: &str,
        cwd: &str,
        stored_reasoning_effort: Option<&str>,
        options: SessionCreateOptions,
    ) -> Result<SessionInfo, SessionResumeError> {
        let effective_mode = if options.prompt_mode.is_direct() {
            self.remember_session_prompt_mode(session_id, PromptMode::Direct);
            PromptMode::Direct
        } else {
            self.prompt_mode_for_session(session_id)
        };
        let effective_options = SessionCreateOptions {
            prompt_mode: effective_mode,
        };
        let kind = self.runtime_for_session(session_id);
        let cached = self.snapshot_adapters();
        self.sync_prompt_mode_to_adapters(&cached, session_id);
        match kind {
            RuntimeKind::Codex => cached
                .codex
                .resume_thread_structured_with_options(
                    session_id,
                    cwd,
                    stored_reasoning_effort,
                    effective_options,
                )
                .await
                .map_err(SessionResumeError::from),
            RuntimeKind::Antigravity => cached
                .agy
                .resume_session_info_with_options(
                    session_id,
                    cwd,
                    stored_reasoning_effort,
                    effective_options,
                )
                .await
                .map_err(|err| {
                    Self::map_acp_resume_error(RuntimeKind::Antigravity, session_id, err)
                }),
            RuntimeKind::Grok => cached
                .grok
                .resume_session_info_with_options(
                    session_id,
                    cwd,
                    stored_reasoning_effort,
                    effective_options,
                )
                .await
                .map_err(|err| Self::map_acp_resume_error(RuntimeKind::Grok, session_id, err)),
            RuntimeKind::Claude => {
                let info = cached
                    .claude
                    .resume_session_with_options(
                        session_id,
                        Some(cwd),
                        stored_reasoning_effort.map(ToOwned::to_owned),
                        effective_options,
                    )
                    .await
                    .map_err(|err| match err {
                        ClaudeError::Rejected(msg) => SessionResumeError {
                            code: "session_resume_rejected",
                            message: msg,
                            is_conflict: true,
                            outcome: Some("rejected"),
                            phase: "driver_resume",
                            session_id: session_id.to_string(),
                            recovery: None,
                            unarchived: false,
                            runtime: "claude",
                        },
                        ClaudeError::Configuration(msg)
                        | ClaudeError::Unavailable { message: msg, .. } => SessionResumeError {
                            code: "runtime_unavailable",
                            message: msg,
                            is_conflict: false,
                            outcome: None,
                            phase: "driver_resume",
                            session_id: session_id.to_string(),
                            recovery: None,
                            unarchived: false,
                            runtime: "claude",
                        },
                        other => SessionResumeError {
                            code: "session_resume_unknown",
                            message: other.to_string(),
                            is_conflict: false,
                            outcome: Some("unknown"),
                            phase: "driver_resume",
                            session_id: session_id.to_string(),
                            recovery: Some("refresh_session"),
                            unarchived: false,
                            runtime: "claude",
                        },
                    })?;
                Ok(SessionInfo {
                    id: info.id,
                    runtime: RuntimeKind::Claude,
                    provider: "claude".into(),
                    name: info.name,
                    status: SessionStatus::Idle,
                    archived: false,
                    model: info.model,
                    reasoning_effort: info.reasoning_effort,
                    cwd: info.cwd,
                    updated_at: None,
                    extra: Value::Null,
                })
            }
        }
    }

    pub(super) fn map_acp_resume_error(
        kind: RuntimeKind,
        session_id: &str,
        err: RuntimeError,
    ) -> SessionResumeError {
        let rt_str = kind.as_str();
        let unavail_code = match kind {
            RuntimeKind::Antigravity => "antigravity_unavailable",
            RuntimeKind::Grok => "grok_unavailable",
            _ => "runtime_unavailable",
        };
        match err {
            RuntimeError::SessionUnavailable { message, .. } => SessionResumeError {
                code: "session_not_found",
                message,
                is_conflict: true,
                outcome: Some("rejected"),
                phase: "acp_lookup",
                session_id: session_id.to_string(),
                recovery: None,
                unarchived: false,
                runtime: rt_str,
            },
            RuntimeError::RpcRejected { message, .. } => SessionResumeError {
                code: "session_resume_rejected",
                message,
                is_conflict: true,
                outcome: Some("rejected"),
                phase: "acp_open",
                session_id: session_id.to_string(),
                recovery: None,
                unarchived: false,
                runtime: rt_str,
            },
            RuntimeError::Configuration { message, .. } | RuntimeError::Process { message, .. } => {
                SessionResumeError {
                    code: unavail_code,
                    message,
                    is_conflict: false,
                    outcome: None,
                    phase: "acp_open",
                    session_id: session_id.to_string(),
                    recovery: None,
                    unarchived: false,
                    runtime: rt_str,
                }
            }
            other => SessionResumeError {
                code: "session_resume_unknown",
                message: other.to_string(),
                is_conflict: false,
                outcome: Some("unknown"),
                phase: "acp_open",
                session_id: session_id.to_string(),
                recovery: Some("refresh_session"),
                unarchived: false,
                runtime: rt_str,
            },
        }
    }

    pub async fn resume_session(&self, session_id: &str, cwd: &str) -> RuntimeResult<SessionInfo> {
        self.resume_session_detailed(session_id, cwd)
            .await
            .map_err(|err| RuntimeError::SessionUnavailable {
                runtime: err.runtime.to_string(),
                message: err.message,
            })
    }

    pub async fn update_session_model(
        &self,
        session_id: &str,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        let kind = self.runtime_for_session(session_id);
        let cached = self.snapshot_adapters();
        self.sync_prompt_mode_to_adapters(&cached, session_id);
        let explicit_mode = self.explicit_prompt_mode_for_session(session_id);
        match kind {
            RuntimeKind::Codex => {
                cached
                    .codex
                    .update_session_model(session_id, model, reasoning_effort)
                    .await
            }
            RuntimeKind::Antigravity => {
                cached
                    .agy
                    .update_session_model(session_id, model, reasoning_effort)
                    .await
            }
            RuntimeKind::Grok => {
                cached
                    .grok
                    .update_session_model(session_id, model, reasoning_effort)
                    .await
            }
            RuntimeKind::Claude => {
                let worker = cached
                    .claude
                    .ensure_worker_with_mode(
                        session_id,
                        None,
                        model.map(ToOwned::to_owned),
                        reasoning_effort.map(ToOwned::to_owned),
                        explicit_mode,
                    )
                    .await
                    .map_err(|e| RuntimeError::Disconnected {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                let snap = worker.snapshot();
                Ok(SessionInfo {
                    id: snap.id,
                    runtime: RuntimeKind::Claude,
                    provider: "claude".into(),
                    name: snap.name,
                    status: SessionStatus::Idle,
                    archived: false,
                    model: snap.model,
                    reasoning_effort: reasoning_effort.map(ToOwned::to_owned),
                    cwd: snap.cwd,
                    updated_at: None,
                    extra: Value::Null,
                })
            }
        }
    }

    pub async fn close_session(&self, session_id: &str) -> RuntimeResult<()> {
        let kind = self.runtime_for_session(session_id);
        let cached = self.snapshot_adapters();
        match kind {
            RuntimeKind::Codex => cached.codex.close_session(session_id).await?,
            RuntimeKind::Antigravity => cached.agy.close_session(session_id).await?,
            RuntimeKind::Grok => cached.grok.close_session(session_id).await?,
            RuntimeKind::Claude => {
                let closed_live = cached.claude.close_session(session_id);
                if !closed_live && cached.claude.find_session(session_id).is_none() {
                    return Err(RuntimeError::SessionUnavailable {
                        runtime: "claude".into(),
                        message: format!(
                            "Claude Code 会话不存在 (session not found: {session_id})"
                        ),
                    });
                }
                self.notify_activity(session_id);
            }
        }
        Ok(())
    }

    /// Fast-path close used when removing members, groups, channels, or rooms.
    ///
    /// Skips ACP subprocess cold starts, Claude transcript disk scans, and Codex
    /// daemon cold starts or full archived-history pagination when offline.
    pub async fn close_session_on_removal(&self, session_id: &str) -> RuntimeResult<()> {
        let kind = self.runtime_for_session(session_id);
        let cached = self.snapshot_adapters();
        match kind {
            RuntimeKind::Codex => cached.codex.close_session_on_removal(session_id).await?,
            RuntimeKind::Antigravity => cached.agy.close_session_on_removal(session_id).await?,
            RuntimeKind::Grok => cached.grok.close_session_on_removal(session_id).await?,
            RuntimeKind::Claude => {
                if cached.claude.close_session(session_id) {
                    self.notify_activity(session_id);
                }
            }
        }
        Ok(())
    }

    pub async fn rename_session(&self, session_id: &str, name: &str) -> RuntimeResult<SessionInfo> {
        if let Some(kind) = self.known_runtime_for_session(session_id) {
            if kind != RuntimeKind::Codex {
                return Err(RuntimeError::Configuration {
                    runtime: kind.as_str().to_string(),
                    message: "当前智能体运行时不支持修改会话名称".into(),
                });
            }
        }
        let cached = self.snapshot_adapters();
        cached.codex.rename_session(session_id, name).await
    }

    pub async fn codex_delete_queued_submission(
        &self,
        thread_id: &str,
        queued_submission_id: &str,
    ) -> RuntimeResult<bool> {
        let cached = self.snapshot_adapters();
        cached
            .codex
            .delete_queued_submission(thread_id, queued_submission_id)
            .await
    }

    pub async fn codex_activation_candidate(
        &self,
        thread_id: &str,
    ) -> RuntimeResult<Option<CodexQueueHead>> {
        let cached = self.snapshot_adapters();
        cached.codex.activation_candidate(thread_id).await
    }

    pub async fn codex_activate_queued_submission(
        &self,
        thread_id: &str,
        queued_submission_id: &str,
    ) -> RuntimeResult<String> {
        let cached = self.snapshot_adapters();
        cached
            .codex
            .activate_queued_submission(thread_id, queued_submission_id)
            .await
    }

    pub async fn codex_read_queue_page(
        &self,
        thread_id: &str,
        cursor: Option<&str>,
    ) -> RuntimeResult<CodexQueuePage> {
        let cached = self.snapshot_adapters();
        cached.codex.read_queue_page(thread_id, cursor).await
    }

    pub async fn codex_read_input_page(
        &self,
        thread_id: &str,
        cursor: Option<&str>,
    ) -> RuntimeResult<CodexInputPage> {
        let cached = self.snapshot_adapters();
        cached.codex.read_input_page(thread_id, cursor).await
    }

    pub async fn list_mcp_servers(&self, session_id: &str) -> RuntimeResult<Vec<McpServerOption>> {
        let kind = self.runtime_for_session(session_id);
        self.list_mcp_servers_for_runtime(kind, session_id, None)
            .await
    }

    pub async fn list_mcp_servers_for_runtime(
        &self,
        kind: RuntimeKind,
        session_id: &str,
        cwd: Option<&str>,
    ) -> RuntimeResult<Vec<McpServerOption>> {
        self.remember_session_runtime(session_id, kind);
        let cached = self.snapshot_adapters();
        self.sync_prompt_mode_to_adapters(&cached, session_id);
        match kind {
            RuntimeKind::Codex => cached.codex.list_mcp_servers(session_id).await,
            RuntimeKind::Claude => {
                let servers = cached
                    .claude
                    .list_mcp_servers_with_cwd(session_id, cwd)
                    .await
                    .map_err(|e| RuntimeError::Disconnected {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                Ok(servers
                    .into_iter()
                    .map(|s| {
                        let errors = match s.status.as_str() {
                            "authentication_required" => vec![CatalogIssue {
                                code: "mcp_authentication_required".into(),
                                error: "MCP 服务器需要认证".into(),
                            }],
                            "unavailable" => vec![CatalogIssue {
                                code: "mcp_server_unavailable".into(),
                                error: "MCP 服务器当前不可用".into(),
                            }],
                            _ => Vec::new(),
                        };
                        McpServerOption {
                            kind: "mcp_server".into(),
                            id: s.id,
                            name: s.name,
                            available: s.available,
                            status: s.status.clone(),
                            tools: s
                                .tools
                                .into_iter()
                                .map(|t| McpToolOption {
                                    name: t.name,
                                    description: t.description,
                                })
                                .collect(),
                            errors,
                            runtime_status: Some(s.status),
                            auth_status: None,
                        }
                    })
                    .collect())
            }
            RuntimeKind::Antigravity | RuntimeKind::Grok => Ok(Vec::new()),
        }
    }

    pub async fn apply_codex_proxy(&self) -> RuntimeResult<()> {
        let (path, perm, proxy) = self.resolve_agent_settings(RuntimeKind::Codex);
        let new_key = (path.clone(), perm.clone(), proxy.clone());
        let new_codex = self.build_codex(&path, &perm, &proxy);
        let old_codex = {
            let mut guard = self.adapters.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref mut cached) = *guard {
                let prev = Arc::clone(&cached.codex);
                cached.codex = Arc::clone(&new_codex);
                cached.codex_key = new_key;
                Some(prev)
            } else {
                None
            }
        };
        if let Some(old) = old_codex {
            old.shutdown().await;
        }
        new_codex.verify_connection().await?;
        Ok(())
    }

    /// Gracefully tear down all hosted runtime child processes and terminal hub streams.
    pub async fn shutdown(&self) {
        self.agent_setup.close(Duration::from_secs(2));
        let taken = self.adapters.lock().ok().and_then(|mut g| g.take());
        if let Some(cached) = taken {
            cached.codex.shutdown().await;
            cached.agy.shutdown().await;
            cached.grok.shutdown().await;
            cached.claude.close_all();
        }
        self.terminal_hub.close_all();
    }
}
