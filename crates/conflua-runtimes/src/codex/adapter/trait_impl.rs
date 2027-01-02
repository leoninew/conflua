use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use serde_json::{json, Value};

use super::*;
use crate::codex::parsing::{
    canonical_session_id_key, is_no_rollout_error, is_thread_not_loaded_error,
    is_unmaterialized_thread_error, same_session_id, workspace_paths_match,
};
use crate::codex::rpc::CodexStdioClient;
use crate::traits::{
    AgentRuntimeAdapter, BoxFuture, DeliveryReceipt, DeliveryRequest, InterruptResult, ModelInfo,
    PromptMode, RuntimeError, RuntimeKind, RuntimeResult, SessionInfo, SessionStatus,
    SubmissionMethod, CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND,
};

impl CodexAdapter {
    pub(super) async fn confirm_interrupt(
        client: &CodexStdioClient,
        thread_id: &str,
        turn_id: &str,
        timeout: Duration,
    ) -> RuntimeResult<()> {
        let deadline = std::time::Instant::now() + timeout.min(Duration::from_secs(5));
        loop {
            match client
                .call(
                    "thread/turns/list",
                    json!({
                        "threadId": thread_id,
                        "limit": 1,
                        "sortDirection": "desc",
                        "itemsView": "notLoaded",
                    }),
                )
                .await
            {
                Ok(page) => {
                    let still_running = page
                        .get("data")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(Value::as_object)
                        .is_some_and(|t| {
                            t.get("id").and_then(Value::as_str) == Some(turn_id)
                                && t.get("status").and_then(Value::as_str) == Some("inProgress")
                        });
                    if !still_running {
                        return Ok(());
                    }
                }
                Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                    return Ok(());
                }
                Err(ref err) if is_no_rollout_error(err) || is_unmaterialized_thread_error(err) => {
                    return Ok(());
                }
                Err(_) => {
                    return Err(RuntimeError::SubmissionUnknown {
                        runtime: "codex".into(),
                        method: "interrupt".into(),
                        message: "打断结果待确认，请先检查会话状态".into(),
                    });
                }
            }
            if std::time::Instant::now() >= deadline {
                return Err(RuntimeError::SubmissionUnknown {
                    runtime: "codex".into(),
                    method: "interrupt".into(),
                    message: "打断结果待确认，请先检查会话状态".into(),
                });
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub(super) async fn confirm_closed(
        client: &CodexStdioClient,
        thread_id: &str,
    ) -> RuntimeResult<()> {
        let loaded = Self::has_loaded_thread(client, thread_id)
            .await
            .map_err(|_| RuntimeError::SubmissionUnknown {
                runtime: "codex".into(),
                method: "close".into(),
                message: "已发出关闭请求，但无法确认会话已卸载；请先查询原会话，不要重复关闭"
                    .into(),
            })?;
        let archived = if loaded {
            false
        } else {
            Self::has_thread_history(client, thread_id, None, true)
                .await
                .map_err(|_| RuntimeError::SubmissionUnknown {
                    runtime: "codex".into(),
                    method: "close".into(),
                    message: "已发出关闭请求，但无法确认会话已卸载；请先查询原会话，不要重复关闭"
                        .into(),
                })?
        };
        if !archived || loaded {
            return Err(RuntimeError::SubmissionUnknown {
                runtime: "codex".into(),
                method: "close".into(),
                message: "无法确认会话已卸载且保留归档历史；请查询原会话，不要重复关闭".into(),
            });
        }
        Ok(())
    }

    pub(super) async fn handle_close_rejection(
        &self,
        client: &CodexStdioClient,
        thread_id: &str,
        code: i64,
        message: &str,
        data: Option<Value>,
    ) -> RuntimeResult<()> {
        let no_rollout = message.to_ascii_lowercase().contains("no rollout found");
        let loaded = match Self::has_loaded_thread(client, thread_id).await {
            Ok(flag) => flag,
            Err(_) => {
                return Err(RuntimeError::RpcRejected {
                    runtime: "codex".into(),
                    code,
                    message: "Codex 拒绝关闭会话".into(),
                    data,
                });
            }
        };
        let (unarchived, archived) = if loaded && !no_rollout {
            (false, false)
        } else {
            let unarchived = match Self::has_thread_history(client, thread_id, None, false).await {
                Ok(flag) => flag,
                Err(_) => {
                    return Err(RuntimeError::RpcRejected {
                        runtime: "codex".into(),
                        code,
                        message: "Codex 拒绝关闭会话".into(),
                        data,
                    });
                }
            };
            let archived = if unarchived {
                false
            } else {
                match Self::has_thread_history(client, thread_id, None, true).await {
                    Ok(flag) => flag,
                    Err(_) => {
                        return Err(RuntimeError::RpcRejected {
                            runtime: "codex".into(),
                            code,
                            message: "Codex 拒绝关闭会话".into(),
                            data,
                        });
                    }
                }
            };
            (unarchived, archived)
        };

        if !loaded && !unarchived {
            self.forget_session(thread_id);
            if archived {
                return Ok(());
            }
            return Err(RuntimeError::SessionUnavailable {
                runtime: "codex".into(),
                message: format!(
                    "Codex 中不存在该会话或会话已失效，无需归档 (session not found: {thread_id})"
                ),
            });
        }
        if !unarchived && !archived && no_rollout {
            tracing::warn!(
                session_id = thread_id,
                reason = %message,
                "Codex loaded session has no persisted rollout during close"
            );
            self.forget_session(thread_id);
            return Err(RuntimeError::SessionUnavailable {
                runtime: "codex".into(),
                message: format!(
                    "Codex 会话尚未持久化且无法归档，无需关闭 (no rollout found: {thread_id})"
                ),
            });
        }
        Err(RuntimeError::RpcRejected {
            runtime: "codex".into(),
            code,
            message: "Codex 拒绝关闭会话".into(),
            data,
        })
    }

    pub(super) async fn steer_fallback_allowed(
        &self,
        client: &CodexStdioClient,
        thread_id: &str,
        expected_turn_id: &str,
    ) -> bool {
        let Ok(info) =
            Self::read_thread_raw(client, thread_id, self.config.session_name_max_length).await
        else {
            return false;
        };
        if info.status == SessionStatus::Idle {
            return true;
        }
        matches!(
            Self::active_turn(client, thread_id).await,
            Ok(Some(ref current)) if current != expected_turn_id
        )
    }

    pub(super) async fn enqueue_or_steer(
        &self,
        client: &CodexStdioClient,
        request: &DeliveryRequest,
    ) -> RuntimeResult<DeliveryReceipt> {
        let effective_mode = if request.prompt_mode.is_direct() {
            PromptMode::Direct
        } else {
            self.prompt_mode_for_session(&request.target_session_id)
        };
        let mut rendered_req;
        let effective_req = if effective_mode.is_direct() && !request.prompt_mode.is_direct() {
            rendered_req = request.clone();
            rendered_req.prompt_mode = PromptMode::Direct;
            &rendered_req
        } else {
            request
        };
        let base_text = effective_req.render_text_with_skill_prefix("$");
        let prepend_direct_prompt = effective_mode.is_direct()
            && !self.is_direct_prompt_announced(&request.target_session_id);
        let text = if prepend_direct_prompt {
            if base_text.is_empty() {
                format!("<conflua-direct-mode>\n{CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND}\n</conflua-direct-mode>")
            } else {
                format!(
                    "<conflua-direct-mode>\n{CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND}\n</conflua-direct-mode>\n\n{base_text}"
                )
            }
        } else {
            base_text
        };
        let input = json!([{ "type": "text", "text": text }]);

        if request.steer_if_active {
            if let Ok(Some(expected_turn_id)) =
                Self::active_turn(client, &request.target_session_id).await
            {
                let steer_res = client
                    .call(
                        "turn/steer",
                        json!({
                            "threadId": request.target_session_id,
                            "expectedTurnId": expected_turn_id,
                            "clientUserMessageId": request.client_message_id,
                            "input": input,
                        }),
                    )
                    .await;
                match steer_res {
                    Ok(val) => {
                        if prepend_direct_prompt {
                            self.mark_direct_prompt_announced(&request.target_session_id);
                        }
                        let sub_id = val
                            .get("turnId")
                            .or_else(|| val.get("id"))
                            .and_then(Value::as_str)
                            .unwrap_or(&expected_turn_id)
                            .to_string();
                        return Ok(DeliveryReceipt {
                            submission_id: sub_id,
                            method: SubmissionMethod::Steer,
                            raw: val,
                        });
                    }
                    Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                        // Fall back to thread/queue/add if server does not implement turn/steer.
                    }
                    Err(RuntimeError::RpcRejected {
                        code: -32600 | -32602,
                        ..
                    }) if self
                        .steer_fallback_allowed(
                            client,
                            &request.target_session_id,
                            &expected_turn_id,
                        )
                        .await =>
                    {
                        // Active turn changed or finished; fall through to queue.
                    }
                    Err(err) => return Err(err),
                }
            }
        }

        let res = client
            .call(
                "thread/queue/add",
                json!({
                    "threadId": request.target_session_id,
                    "clientUserMessageId": request.client_message_id,
                    "input": input,
                }),
            )
            .await
            .map_err(|err| match err {
                RuntimeError::RpcRejected {
                    code: -32602..=-32600,
                    message,
                    ..
                } => RuntimeError::DeliveryRejected {
                    runtime: "codex".into(),
                    message,
                },
                RuntimeError::RpcRejected { message, .. } => RuntimeError::SubmissionUnknown {
                    runtime: "codex".into(),
                    method: "queue".into(),
                    message,
                },
                other => other,
            })?;

        let receipt = res.get("queuedSubmission").unwrap_or(&res);
        let sub_id = receipt
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Queue receipt missing submission id".into(),
            })?
            .to_string();
        if let Some(cid) = receipt.get("clientUserMessageId").and_then(Value::as_str) {
            if cid != request.client_message_id {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Queue receipt clientUserMessageId mismatch".into(),
                });
            }
        }
        if prepend_direct_prompt {
            self.mark_direct_prompt_announced(&request.target_session_id);
        }
        Ok(DeliveryReceipt {
            submission_id: sub_id,
            method: SubmissionMethod::Queue,
            raw: receipt.clone(),
        })
    }
}

impl AgentRuntimeAdapter for CodexAdapter {
    fn runtime(&self) -> RuntimeKind {
        RuntimeKind::Codex
    }

    fn list_sessions<'a>(
        &'a self,
        workspace_path: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<SessionInfo>>> {
        Box::pin(async move {
            let client = self.ensure_client().await?;
            let max_name_length = self.config.session_name_max_length;

            // Fetch active history, archived history, and loaded thread IDs concurrently.
            let (active_res, archived_res, loaded_res) = tokio::join!(
                Self::list_history_threads(&client, workspace_path, false, max_name_length),
                Self::list_history_threads(&client, workspace_path, true, max_name_length),
                Self::list_loaded_thread_ids(&client),
            );

            let mut order: Vec<String> = Vec::new();
            let mut result: HashMap<String, SessionInfo> = HashMap::new();
            for list in [active_res?, archived_res?] {
                for info in list {
                    let key = canonical_session_id_key(&info.id);
                    if let Entry::Vacant(slot) = result.entry(key.clone()) {
                        order.push(key);
                        slot.insert(info);
                    }
                }
            }

            let loaded_ids = match loaded_res {
                Ok(ids) => ids,
                Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                    return Ok(order
                        .into_iter()
                        .filter_map(|k| result.remove(&k))
                        .collect());
                }
                Err(err) => return Err(err),
            };

            let loaded_set: HashSet<String> = loaded_ids
                .iter()
                .map(|id| canonical_session_id_key(id))
                .collect();

            for (key, info) in &mut result {
                if !loaded_set.contains(key) {
                    info.status = SessionStatus::Unavailable;
                }
            }

            let mut sorted_loaded: Vec<String> = loaded_ids;
            sorted_loaded.sort();
            sorted_loaded.dedup_by(|a, b| same_session_id(a, b));

            // Bounded-concurrency `thread/read` across loaded threads (eliminates serial N+1 RPC).
            let client_ref = Arc::clone(&client);
            let mut read_results: Vec<(usize, String, RuntimeResult<SessionInfo>)> =
                stream::iter(sorted_loaded.into_iter().enumerate())
                    .map(move |(idx, sid)| {
                        let c = Arc::clone(&client_ref);
                        async move {
                            let res = Self::read_thread_raw(&c, &sid, max_name_length).await;
                            (idx, sid, res)
                        }
                    })
                    .buffer_unordered(CODEX_LIST_SESSIONS_READ_CONCURRENCY)
                    .collect()
                    .await;
            read_results.sort_by_key(|(idx, _, _)| *idx);

            for (_, sid, read_res) in read_results {
                let key = canonical_session_id_key(&sid);
                let mut info = match read_res {
                    Ok(read_info) => {
                        if !same_session_id(&read_info.id, &sid) {
                            return Err(RuntimeError::Disconnected {
                                runtime: "codex".into(),
                                message: "Loaded Codex session identity mismatch".into(),
                            });
                        }
                        self.remember_session(&read_info);
                        read_info
                    }
                    Err(ref err) if is_no_rollout_error(err) => {
                        if let Some(cached) = self.get_remembered_session(&sid) {
                            let mut info = cached;
                            info.archived = false;
                            if !info.status.is_usable() {
                                info.status = SessionStatus::Idle;
                            }
                            info
                        } else if let Some(existing) = result.get(&key) {
                            let mut info = existing.clone();
                            if !info.status.is_usable() {
                                info.status = SessionStatus::Idle;
                            }
                            info
                        } else {
                            self.fallback_loaded_session(&sid)
                        }
                    }
                    Err(err) => return Err(err),
                };

                if let Some(wp) = workspace_path {
                    match info.cwd.as_deref() {
                        None => {
                            if !result.contains_key(&key) {
                                continue;
                            }
                        }
                        Some(cwd) => {
                            if !workspace_paths_match(cwd, wp) {
                                result.remove(&key);
                                continue;
                            }
                        }
                    }
                }

                if let Some(existing) = result.get(&key) {
                    info.archived = existing.archived;
                } else {
                    order.push(key.clone());
                }
                result.insert(key, info);
            }

            Ok(order
                .into_iter()
                .filter_map(|k| result.remove(&k))
                .collect())
        })
    }

    fn list_models<'a>(
        &'a self,
        _session_id: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<ModelInfo>>> {
        Box::pin(async move { self.list_models_for_provider(None).await })
    }

    fn deliver<'a>(
        &'a self,
        request: &'a DeliveryRequest,
    ) -> BoxFuture<'a, RuntimeResult<DeliveryReceipt>> {
        Box::pin(async move {
            let client = self.ensure_client().await?;
            match self.enqueue_or_steer(&client, request).await {
                Err(err) if is_thread_not_loaded_error(&err, &request.target_session_id) => {
                    self.resume_thread_with_effort(
                        &request.target_session_id,
                        &request.workspace_path,
                        request.preferred_reasoning_effort.as_deref(),
                    )
                    .await?;
                    self.enqueue_or_steer(&client, request).await
                }
                other => other,
            }
        })
    }

    fn interrupt<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<InterruptResult>> {
        Box::pin(async move {
            let client = self.ensure_client().await?;
            let current = match self.read_thread(session_id).await {
                Ok(info) if info.is_usable() => info,
                Ok(_) | Err(RuntimeError::SessionUnavailable { .. }) => {
                    return Err(RuntimeError::RpcRejected {
                        runtime: "codex".into(),
                        code: -32000,
                        message: "目标会话当前不可用".into(),
                        data: Some(json!({ "confluaCode": "session_unavailable" })),
                    });
                }
                Err(err) => return Err(err),
            };
            if current.status == SessionStatus::Idle {
                return Ok(InterruptResult {
                    session_id: session_id.to_string(),
                    interrupted: false,
                    detail: None,
                });
            }
            let Some(turn_id) = Self::active_turn(&client, session_id).await? else {
                return Err(RuntimeError::RpcRejected {
                    runtime: "codex".into(),
                    code: -32001,
                    message: "无法定位正在运行的轮次，请刷新会话状态".into(),
                    data: Some(json!({ "confluaCode": "session_interrupt_turn_unavailable" })),
                });
            };
            let res = match client
                .call(
                    "turn/interrupt",
                    json!({ "threadId": session_id, "turnId": turn_id }),
                )
                .await
            {
                Ok(val) => val,
                Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                    return Err(RuntimeError::RpcRejected {
                        runtime: "codex".into(),
                        code: -32601,
                        message: "当前会话不支持打断".into(),
                        data: Some(json!({ "confluaCode": "session_interrupt_unsupported" })),
                    });
                }
                Err(RuntimeError::RpcRejected { code, data, .. }) => {
                    return Err(RuntimeError::RpcRejected {
                        runtime: "codex".into(),
                        code,
                        message: "打断请求未被接受".into(),
                        data: Some(json!({
                            "confluaCode": "session_interrupt_rejected",
                            "raw": data,
                        })),
                    });
                }
                Err(_) => {
                    return Err(RuntimeError::SubmissionUnknown {
                        runtime: "codex".into(),
                        method: "interrupt".into(),
                        message: "打断结果待确认，请先检查会话状态".into(),
                    });
                }
            };
            Self::confirm_interrupt(&client, session_id, &turn_id, self.config.timeout).await?;
            Ok(InterruptResult {
                session_id: session_id.to_string(),
                interrupted: res
                    .get("interrupted")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                detail: Some(turn_id),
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
            self.update_session_model_with_cwd(session_id, None, model, reasoning_effort)
                .await
        })
    }

    fn close_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, RuntimeResult<()>> {
        Box::pin(async move {
            let client = self.ensure_client().await?;
            match client
                .call("thread/archive", json!({ "threadId": session_id }))
                .await
            {
                Ok(_) => {
                    Self::confirm_closed(&client, session_id).await?;
                    self.forget_session(session_id);
                    Ok(())
                }
                Err(RuntimeError::RpcRejected {
                    code,
                    message,
                    data,
                    ..
                }) => {
                    tracing::warn!(
                        session_id,
                        code,
                        message = %message,
                        ?data,
                        "Codex rejected thread/archive"
                    );
                    if !matches!(code, -32602..=-32600) {
                        return Err(RuntimeError::SubmissionUnknown {
                            runtime: "codex".into(),
                            method: "close".into(),
                            message: "Codex 关闭结果待确认，请查询原会话，不要重复关闭".into(),
                        });
                    }
                    if code == -32601 {
                        return Err(RuntimeError::RpcRejected {
                            runtime: "codex".into(),
                            code,
                            message: "当前 Codex 版本不支持关闭会话".into(),
                            data,
                        });
                    }
                    self.handle_close_rejection(&client, session_id, code, &message, data)
                        .await
                }
                Err(err) => Err(RuntimeError::SubmissionUnknown {
                    runtime: "codex".into(),
                    method: "close".into(),
                    message: format!(
                        "Codex 会话关闭结果待确认，请先查询原会话，不要重复关闭: {err}"
                    ),
                }),
            }
        })
    }

    fn close_session_on_removal<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<()>> {
        Box::pin(async move {
            let Some(client) = self.live_client().await else {
                self.forget_session(session_id);
                return Ok(());
            };
            let loaded = Self::has_loaded_thread(&client, session_id)
                .await
                .map_err(|err| RuntimeError::SubmissionUnknown {
                    runtime: "codex".into(),
                    method: "close".into(),
                    message: format!(
                        "无法确认 Codex 会话加载状态，请先查询原会话，不要重复关闭: {err}"
                    ),
                })?;
            if !loaded {
                self.forget_session(session_id);
                return Ok(());
            }
            match client
                .call("thread/archive", json!({ "threadId": session_id }))
                .await
            {
                Ok(_) => {
                    let still_loaded =
                        Self::has_loaded_thread(&client, session_id)
                            .await
                            .map_err(|_| {
                                RuntimeError::SubmissionUnknown {
                            runtime: "codex".into(),
                            method: "close".into(),
                            message:
                                "已发出关闭请求，但无法确认会话已卸载；请先查询原会话，不要重复关闭"
                                    .into(),
                        }
                            })?;
                    if still_loaded {
                        return Err(RuntimeError::SubmissionUnknown {
                            runtime: "codex".into(),
                            method: "close".into(),
                            message: "无法确认会话已卸载且保留归档历史；请查询原会话，不要重复关闭"
                                .into(),
                        });
                    }
                    self.forget_session(session_id);
                    Ok(())
                }
                Err(RuntimeError::RpcRejected {
                    code,
                    message,
                    data,
                    ..
                }) => {
                    tracing::warn!(
                        session_id,
                        code,
                        message = %message,
                        ?data,
                        "Codex rejected thread/archive"
                    );
                    if !matches!(code, -32602..=-32600) {
                        return Err(RuntimeError::SubmissionUnknown {
                            runtime: "codex".into(),
                            method: "close".into(),
                            message: "Codex 关闭结果待确认，请查询原会话，不要重复关闭".into(),
                        });
                    }
                    if code == -32601 {
                        return Err(RuntimeError::RpcRejected {
                            runtime: "codex".into(),
                            code,
                            message: "当前 Codex 版本不支持关闭会话".into(),
                            data,
                        });
                    }
                    if message.to_ascii_lowercase().contains("no rollout found") {
                        self.forget_session(session_id);
                        return Ok(());
                    }
                    let still_loaded = Self::has_loaded_thread(&client, session_id)
                        .await
                        .map_err(|err| RuntimeError::SubmissionUnknown {
                            runtime: "codex".into(),
                            method: "close".into(),
                            message: format!(
                                "已发出关闭请求，但无法确认会话加载状态；请先查询原会话，不要重复关闭: {err}"
                            ),
                        })?;
                    if !still_loaded {
                        self.forget_session(session_id);
                        return Ok(());
                    }
                    Err(RuntimeError::RpcRejected {
                        runtime: "codex".into(),
                        code,
                        message: "Codex 拒绝关闭会话".into(),
                        data,
                    })
                }
                Err(err) => Err(RuntimeError::SubmissionUnknown {
                    runtime: "codex".into(),
                    method: "close".into(),
                    message: format!(
                        "Codex 会话关闭结果待确认，请先查询原会话，不要重复关闭: {err}"
                    ),
                }),
            }
        })
    }

    fn shutdown<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            self.clear_remembered_sessions();
            let client = self.client.lock().await.take();
            if let Some(c) = client {
                c.close().await;
            }
        })
    }
}
