use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use conflua_domain::VERSION;
use serde_json::{json, Value};

use super::*;
use crate::codex::parsing::{
    apply_thread_envelope, canonical_session_id_key, is_no_rollout_error,
    is_thread_not_loaded_error, is_unmaterialized_thread_error, model_matches, parse_mcp_catalog,
    parse_model_list, parse_session, parse_thread_response, permission_policy, same_session_id,
    workspace_paths_match, CODEX_SESSION_MISSING_MESSAGE, CODEX_SOURCE_KINDS,
};
use crate::codex::rpc::CodexStdioClient;
use crate::process::https_proxy_overrides;
use crate::traits::{
    McpServerOption, ModelInfo, RuntimeError, RuntimeResult, SessionCreateOptions, SessionInfo,
};

impl CodexAdapter {
    pub(super) async fn ensure_client(&self) -> RuntimeResult<Arc<CodexStdioClient>> {
        let mut guard = self.client.lock().await;
        if let Some(existing) = guard.as_ref() {
            if !existing.is_closed() {
                return Ok(Arc::clone(existing));
            }
        }
        self.clear_remembered_sessions();
        let env: BTreeMap<String, String> = https_proxy_overrides(&self.config.https_proxy);
        let env_opt = (!env.is_empty()).then_some(&env);
        let client = Arc::new(
            CodexStdioClient::spawn_with_close(
                &self.config.command,
                self.config.timeout,
                env_opt,
                self.on_notification.clone(),
                self.on_close.clone(),
            )
            .await?,
        );
        client
            .call(
                "initialize",
                json!({
                    "clientInfo": { "name": "conflua", "version": VERSION },
                    "capabilities": { "experimentalApi": true },
                }),
            )
            .await?;
        client.notify("initialized", json!({})).await?;
        *guard = Some(Arc::clone(&client));
        Ok(client)
    }

    pub(super) async fn list_loaded_thread_ids(
        client: &CodexStdioClient,
    ) -> RuntimeResult<Vec<String>> {
        let mut loaded = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen = HashSet::new();
        loop {
            let page = client
                .call(
                    "thread/loaded/list",
                    json!({
                        "cursor": cursor,
                        "limit": 100,
                    }),
                )
                .await?;
            let Some(ids) = page.get("data").and_then(Value::as_array) else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid loaded Codex session list".into(),
                });
            };
            for value in ids {
                let Some(id) = value.as_str() else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid loaded Codex session list".into(),
                    });
                };
                loaded.push(id.to_string());
            }
            match page.get("nextCursor") {
                None | Some(Value::Null) => return Ok(loaded),
                Some(Value::String(next)) if !next.is_empty() && seen.insert(next.clone()) => {
                    cursor = Some(next.clone());
                }
                _ => {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid loaded Codex pagination cursor".into(),
                    });
                }
            }
        }
    }

    pub(super) async fn has_loaded_thread(
        client: &CodexStdioClient,
        thread_id: &str,
    ) -> RuntimeResult<bool> {
        let mut cursor: Option<String> = None;
        let mut seen = HashSet::new();
        loop {
            let page = client
                .call(
                    "thread/loaded/list",
                    json!({
                        "cursor": cursor,
                        "limit": 100,
                    }),
                )
                .await?;
            let Some(ids) = page.get("data").and_then(Value::as_array) else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid loaded Codex session list".into(),
                });
            };
            for value in ids {
                let Some(id) = value.as_str() else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid loaded Codex session list".into(),
                    });
                };
                if same_session_id(id, thread_id) {
                    return Ok(true);
                }
            }
            match page.get("nextCursor") {
                None | Some(Value::Null) => return Ok(false),
                Some(Value::String(next)) if !next.is_empty() && seen.insert(next.clone()) => {
                    cursor = Some(next.clone());
                }
                _ => {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid loaded Codex pagination cursor".into(),
                    });
                }
            }
        }
    }

    pub(super) async fn list_history_threads(
        client: &CodexStdioClient,
        working_path: Option<&str>,
        archived: bool,
        max_name_length: usize,
    ) -> RuntimeResult<Vec<SessionInfo>> {
        let mut items = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen = HashSet::new();
        loop {
            let mut params = json!({
                "cursor": cursor,
                "limit": 100,
                "modelProviders": [],
                "sourceKinds": CODEX_SOURCE_KINDS,
                "archived": archived,
                "useStateDbOnly": true,
            });
            if let Some(cwd) = working_path {
                params["cwd"] = Value::String(cwd.to_string());
            }
            let page = client.call("thread/list", params).await?;
            let Some(rows) = page.get("data").and_then(Value::as_array) else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Missing Codex session list".into(),
                });
            };
            for row in rows {
                items.push(parse_session(row, max_name_length, archived)?);
            }
            match page.get("nextCursor") {
                None | Some(Value::Null) => return Ok(items),
                Some(Value::String(next)) if !next.is_empty() && seen.insert(next.clone()) => {
                    cursor = Some(next.clone());
                }
                _ => {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex pagination cursor".into(),
                    });
                }
            }
        }
    }

    pub(super) async fn has_thread_history(
        client: &CodexStdioClient,
        thread_id: &str,
        working_path: Option<&str>,
        archived: bool,
    ) -> RuntimeResult<bool> {
        let mut cursor: Option<String> = None;
        let mut seen = HashSet::new();
        loop {
            let mut params = json!({
                "cursor": cursor,
                "limit": 100,
                "modelProviders": [],
                "sourceKinds": CODEX_SOURCE_KINDS,
                "archived": archived,
                "useStateDbOnly": true,
            });
            if let Some(cwd) = working_path {
                params["cwd"] = Value::String(cwd.to_string());
            }
            let page = client.call("thread/list", params).await?;
            let Some(rows) = page.get("data").and_then(Value::as_array) else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Missing Codex session list".into(),
                });
            };
            for row in rows {
                if let Some(id) = row.get("id").and_then(Value::as_str) {
                    if same_session_id(id, thread_id) {
                        return Ok(true);
                    }
                }
            }
            match page.get("nextCursor") {
                None | Some(Value::Null) => return Ok(false),
                Some(Value::String(next)) if !next.is_empty() && seen.insert(next.clone()) => {
                    cursor = Some(next.clone());
                }
                _ => {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex pagination cursor".into(),
                    });
                }
            }
        }
    }

    pub(super) async fn read_thread_raw(
        client: &CodexStdioClient,
        thread_id: &str,
        max_name_length: usize,
    ) -> RuntimeResult<SessionInfo> {
        let payload = client
            .call(
                "thread/read",
                json!({
                    "threadId": thread_id,
                    "includeTurns": false
                }),
            )
            .await?;
        parse_thread_response(&payload, max_name_length, false)
    }

    pub(super) async fn active_turn(
        client: &CodexStdioClient,
        thread_id: &str,
    ) -> RuntimeResult<Option<String>> {
        let result = match client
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
            Ok(val) => val,
            Err(RuntimeError::RpcRejected { code: -32601, .. }) => return Ok(None),
            Err(ref err) if is_unmaterialized_thread_error(err) || is_no_rollout_error(err) => {
                return Ok(None);
            }
            Err(err) => return Err(err),
        };
        let Some(data) = result.get("data").and_then(Value::as_array) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex turn page".into(),
            });
        };
        let Some(turn) = data.first() else {
            return Ok(None);
        };
        let Some(obj) = turn.as_object() else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Invalid Codex turn".into(),
            });
        };
        if obj.get("status").and_then(Value::as_str) != Some("inProgress") {
            return Ok(None);
        }
        let turn_id = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex active turn identity".into(),
            })?;
        Ok(Some(turn_id.to_string()))
    }

    /// Create a brand-new Codex session via `thread/start`, matching Python `sessions.create_session`.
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

    /// Create a brand-new Codex session with explicit [`SessionCreateOptions`].
    ///
    /// In `PromptMode::Direct`, records direct mode for the created session so the first
    /// delivered turn announces `CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND` and all turns omit the
    /// collaboration metadata footer.
    pub async fn create_session_with_options(
        &self,
        working_path: &str,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
        options: SessionCreateOptions,
    ) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        let (approval_policy, sandbox) = permission_policy(&self.config.permission);
        let mut start_params = json!({
            "cwd": working_path,
            "approvalPolicy": approval_policy,
            "sandbox": sandbox,
        });
        let requested_model = model.map(str::trim).filter(|s| !s.is_empty());
        if let Some(m) = requested_model {
            start_params["model"] = Value::String(m.to_string());
        }
        let requested_effort = reasoning_effort.map(str::trim).filter(|s| !s.is_empty());
        if let Some(e) = requested_effort {
            start_params["config"] = json!({ "model_reasoning_effort": e });
        }

        let result = client.call("thread/start", start_params).await?;

        let mut info = match parse_thread_response(
            &result,
            self.config.session_name_max_length,
            false,
        ) {
            Ok(parsed) => parsed,
            Err(parse_err) => {
                let raw_id = result
                    .get("thread")
                    .and_then(|t| t.get("id"))
                    .or_else(|| result.get("id"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let Some(thread_id) = raw_id else {
                    return Err(parse_err);
                };
                match Self::read_thread_raw(&client, thread_id, self.config.session_name_max_length)
                    .await
                {
                    Ok(mut read_info) => {
                        apply_thread_envelope(&result, &mut read_info);
                        read_info
                    }
                    Err(ref err) if is_no_rollout_error(err) => {
                        tracing::debug!(
                            thread_id,
                            reason = %err,
                            "thread/read returned no rollout right after thread/start; using thread/start payload"
                        );
                        Self::synthesize_started_session(
                            &result,
                            thread_id,
                            self.config.session_name_max_length,
                        )
                    }
                    Err(read_err) => return Err(read_err),
                }
            }
        };

        info.id = canonical_session_id_key(&info.id);

        let actual_cwd = info
            .cwd
            .as_deref()
            .ok_or_else(|| RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Created Codex session has no working directory".into(),
            })?;
        if !workspace_paths_match(actual_cwd, working_path) {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Created Codex session directory does not match".into(),
            });
        }
        if let Some(req_model) = requested_model {
            if !model_matches(req_model, &info) {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Created Codex session model does not match".into(),
                });
            }
        }
        if let Some(req_effort) = requested_effort {
            if info.reasoning_effort.as_deref() != Some(req_effort) {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Created Codex session reasoning effort does not match".into(),
                });
            }
        }

        self.remember_session(&info);
        self.mark_subscribed(&info.id);
        self.remember_session_prompt_mode(&info.id, options.prompt_mode);
        self.clear_direct_prompt_announced(&info.id);
        Ok(info)
    }

    pub(super) fn classify_rename_error(err: RuntimeError, session_id: &str) -> RuntimeError {
        match err {
            RuntimeError::RpcRejected {
                code,
                message,
                data,
                ..
            } => {
                let detail = message.to_ascii_lowercase();
                if code != -32601
                    && [
                        "not found",
                        "no rollout found",
                        "unknown thread",
                        "does not exist",
                    ]
                    .iter()
                    .any(|tok| detail.contains(tok))
                {
                    return RuntimeError::SessionUnavailable {
                        runtime: "codex".into(),
                        message: format!("会话不存在或无法查询 ({message}): {session_id}"),
                    };
                }
                RuntimeError::RpcRejected {
                    runtime: "codex".into(),
                    code,
                    message,
                    data,
                }
            }
            other => other,
        }
    }

    /// Rename a Codex session over the persistent app-server client, matching Python
    /// `sessions.rename_session` and tolerating freshly-started unpersisted loaded threads.
    pub async fn rename_session(&self, session_id: &str, name: &str) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        if Self::has_thread_history(&client, session_id, None, true).await? {
            return Err(RuntimeError::RpcRejected {
                runtime: "codex".into(),
                code: -32600,
                message: "会话已归档，无法修改名称".into(),
                data: None,
            });
        }
        if let Err(err) = client
            .call(
                "thread/name/set",
                json!({ "threadId": session_id, "name": name }),
            )
            .await
        {
            return Err(Self::classify_rename_error(err, session_id));
        }

        let info = match Self::read_thread_raw(
            &client,
            session_id,
            self.config.session_name_max_length,
        )
        .await
        {
            Ok(parsed) => parsed,
            Err(err) if is_no_rollout_error(&err) => {
                match Self::has_loaded_thread(&client, session_id).await {
                    Ok(true) => {
                        let mut fallback = self.fallback_loaded_session(session_id);
                        fallback.name = name.to_string();
                        self.remember_session(&fallback);
                        return Ok(fallback);
                    }
                    Ok(false) => {
                        self.forget_session(session_id);
                        return Err(RuntimeError::SessionUnavailable {
                            runtime: "codex".into(),
                            message: format!(
                                "no rollout found for thread id {session_id}: {CODEX_SESSION_MISSING_MESSAGE}"
                            ),
                        });
                    }
                    Err(_) => return Err(Self::classify_rename_error(err, session_id)),
                }
            }
            Err(err) => return Err(Self::classify_rename_error(err, session_id)),
        };

        if !same_session_id(&info.id, session_id) {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Codex session identity mismatch".into(),
            });
        }
        if info.name != name {
            return Err(RuntimeError::RpcRejected {
                runtime: "codex".into(),
                code: -32600,
                message: "Codex 未确认会话的新名称".into(),
                data: None,
            });
        }
        self.remember_session(&info);
        Ok(info)
    }

    pub async fn read_thread(&self, thread_id: &str) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        match Self::read_thread_raw(&client, thread_id, self.config.session_name_max_length).await {
            Ok(info) => {
                if !same_session_id(&info.id, thread_id) {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Codex session identity mismatch".into(),
                    });
                }
                self.remember_session(&info);
                Ok(info)
            }
            Err(err) if is_no_rollout_error(&err) => {
                match Self::has_loaded_thread(&client, thread_id).await {
                    Ok(true) => {
                        let fallback = self.fallback_loaded_session(thread_id);
                        self.remember_session(&fallback);
                        Ok(fallback)
                    }
                    Ok(false) => {
                        self.forget_session(thread_id);
                        Err(RuntimeError::SessionUnavailable {
                            runtime: "codex".into(),
                            message: format!(
                                "no rollout found for thread id {thread_id}: {CODEX_SESSION_MISSING_MESSAGE}"
                            ),
                        })
                    }
                    Err(_) => Err(err),
                }
            }
            Err(err) if is_thread_not_loaded_error(&err, thread_id) => {
                self.forget_session(thread_id);
                Err(RuntimeError::SessionUnavailable {
                    runtime: "codex".into(),
                    message: format!(
                        "thread not loaded: {thread_id}: {CODEX_SESSION_MISSING_MESSAGE}"
                    ),
                })
            }
            Err(err) => Err(err),
        }
    }

    pub(super) fn cached_models_for(&self, key: &Option<String>) -> Option<Vec<ModelInfo>> {
        self.model_cache.lock().ok().and_then(|cache| {
            cache
                .get(key)
                .filter(|(fetched_at, _)| fetched_at.elapsed() < CODEX_MODEL_CACHE_TTL)
                .map(|(_, models)| models.clone())
        })
    }

    pub async fn list_models_for_provider(
        &self,
        provider: Option<&str>,
    ) -> RuntimeResult<Vec<ModelInfo>> {
        let cache_key = provider
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        if let Some(hit) = self.cached_models_for(&cache_key) {
            return Ok(hit);
        }

        let _sf_guard = self.model_refresh_lock.lock().await;
        if let Some(hit) = self.cached_models_for(&cache_key) {
            return Ok(hit);
        }

        let client = self.ensure_client().await?;
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen = HashSet::new();
        loop {
            let mut params = json!({
                "includeHidden": false,
                "limit": 100,
                "cursor": cursor,
            });
            if let Some(ref p) = cache_key {
                params["modelProvider"] = Value::String(p.clone());
            }
            let payload = client.call("model/list", params).await?;
            all.extend(parse_model_list(&payload));
            let next = payload
                .get("nextCursor")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            match next {
                Some(c) if seen.insert(c.clone()) => cursor = Some(c),
                _ => {
                    if let Ok(mut cache) = self.model_cache.lock() {
                        cache.insert(cache_key, (Instant::now(), all.clone()));
                    }
                    return Ok(all);
                }
            }
        }
    }

    /// Verify Codex app-server connectivity by spawning/initializing the client if needed.
    pub async fn verify_connection(&self) -> RuntimeResult<()> {
        self.ensure_client().await.map(|_| ())
    }

    /// Return the subset of `session_ids` that are currently loaded/connected on the Codex daemon.
    pub async fn connected_thread_ids(
        &self,
        session_ids: &[String],
    ) -> RuntimeResult<HashSet<String>> {
        if session_ids.is_empty() {
            return Ok(HashSet::new());
        }
        let client = self.ensure_client().await?;
        let loaded = Self::list_loaded_thread_ids(&client).await?;
        let mut connected = HashSet::new();
        for sid in session_ids {
            if loaded.iter().any(|l| same_session_id(l, sid)) {
                connected.insert(sid.clone());
            }
        }
        Ok(connected)
    }

    pub async fn list_mcp_servers(&self, thread_id: &str) -> RuntimeResult<Vec<McpServerOption>> {
        let client = self.ensure_client().await?;
        let mut servers = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen_cursors: HashSet<String> = HashSet::new();
        let mut seen_servers: HashSet<String> = HashSet::new();
        let mut include_thread_id = !thread_id.trim().is_empty();
        loop {
            let mut params = json!({
                "cursor": cursor,
                "limit": 100,
                "detail": "toolsAndAuthOnly"
            });
            if include_thread_id {
                params["threadId"] = Value::String(thread_id.to_string());
            }
            let payload = match client.call("mcpServerStatus/list", params).await {
                Ok(p) => p,
                Err(RuntimeError::RpcRejected { code: -32600, .. })
                    if include_thread_id && cursor.is_none() =>
                {
                    include_thread_id = false;
                    continue;
                }
                Err(err) => return Err(err),
            };
            let (page, next) = parse_mcp_catalog(&payload);
            for srv in page {
                if !seen_servers.insert(srv.name.clone()) {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Duplicate MCP server identity".into(),
                    });
                }
                servers.push(srv);
            }
            match next {
                Some(c) => {
                    if !seen_cursors.insert(c.clone()) {
                        return Err(RuntimeError::Disconnected {
                            runtime: "codex".into(),
                            message: "Invalid MCP pagination cursor".into(),
                        });
                    }
                    cursor = Some(c);
                }
                None => return Ok(servers),
            }
        }
    }

    pub async fn update_session_model_with_cwd(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        let client = self.ensure_client().await?;
        let current_thread = self.read_thread(session_id).await.ok();
        let provider_hint = current_thread.as_ref().map(|t| t.provider.as_str());
        let mut available_models = self
            .list_models_for_provider(provider_hint)
            .await
            .unwrap_or_default();
        if available_models.is_empty() && provider_hint.is_some() {
            available_models = self
                .list_models_for_provider(None)
                .await
                .unwrap_or_default();
        }
        if let Some(req_model) = model.map(str::trim).filter(|s| !s.is_empty()) {
            if !available_models.is_empty() {
                let selected = available_models.iter().find(|m| m.model_id == req_model);
                let Some(selected) = selected else {
                    return Err(RuntimeError::RpcRejected {
                        runtime: "codex".into(),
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
                            runtime: "codex".into(),
                            code: -32602,
                            message: "推理强度不受当前模型支持，请刷新列表".into(),
                            data: Some(json!({ "confluaCode": "session_model_update_rejected" })),
                        });
                    }
                }
            }
        }

        let mut settings_params = json!({ "threadId": session_id });
        if let Some(m) = model {
            settings_params["model"] = Value::String(m.to_string());
        }
        if let Some(e) = reasoning_effort {
            settings_params["effort"] = Value::String(e.to_string());
        }
        let res = match client
            .call("thread/settings/update", settings_params.clone())
            .await
        {
            Ok(val) => val,
            Err(err) if is_thread_not_loaded_error(&err, session_id) => {
                if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
                    let _ = self.resume_thread(session_id, dir).await?;
                    client
                        .call("thread/settings/update", settings_params)
                        .await
                        .map_err(|e| Self::classify_model_update_error(e, true))?
                } else {
                    return Err(Self::classify_model_update_error(err, false));
                }
            }
            Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                let mut fallback = json!({ "threadId": session_id });
                if let Some(m) = model {
                    fallback["model"] = Value::String(m.to_string());
                }
                if let Some(e) = reasoning_effort {
                    fallback["reasoningEffort"] = Value::String(e.to_string());
                }
                client
                    .call("thread/setModel", fallback)
                    .await
                    .map_err(|e| Self::classify_model_update_error(e, true))?
            }
            Err(err) => return Err(Self::classify_model_update_error(err, true)),
        };
        if let Ok(parsed) = parse_thread_response(&res, self.config.session_name_max_length, false)
        {
            self.remember_session(&parsed);
            return Ok(parsed);
        }
        match Self::read_thread_raw(&client, session_id, self.config.session_name_max_length).await
        {
            Ok(parsed) => {
                self.remember_session(&parsed);
                Ok(parsed)
            }
            Err(ref err) if is_no_rollout_error(err) => {
                if Self::has_loaded_thread(&client, session_id)
                    .await
                    .unwrap_or(false)
                {
                    let mut updated = self.fallback_loaded_session(session_id);
                    if let Some(m) = model.map(str::trim).filter(|s| !s.is_empty()) {
                        updated.model = Some(m.to_string());
                    }
                    if let Some(e) = reasoning_effort.map(str::trim).filter(|s| !s.is_empty()) {
                        updated.reasoning_effort = Some(e.to_string());
                    }
                    self.remember_session(&updated);
                    return Ok(updated);
                }
                self.read_thread(session_id)
                    .await
                    .map_err(|e| Self::classify_model_update_error(e, true))
            }
            Err(_) => self
                .read_thread(session_id)
                .await
                .map_err(|e| Self::classify_model_update_error(e, true)),
        }
    }

    pub(super) fn classify_model_update_error(err: RuntimeError, attempted: bool) -> RuntimeError {
        match err {
            RuntimeError::RpcRejected {
                code,
                message,
                data,
                ..
            } => {
                let has_code = data
                    .as_ref()
                    .and_then(|d| d.get("confluaCode"))
                    .and_then(Value::as_str)
                    .is_some();
                RuntimeError::RpcRejected {
                    runtime: "codex".into(),
                    code,
                    message: if has_code {
                        message
                    } else {
                        "模型切换请求未被接受".into()
                    },
                    data: if has_code {
                        data
                    } else {
                        Some(json!({ "confluaCode": "session_model_update_rejected" }))
                    },
                }
            }
            _ if attempted => RuntimeError::SubmissionUnknown {
                runtime: "codex".into(),
                method: "model_update".into(),
                message: "模型切换结果待确认".into(),
            },
            other => other,
        }
    }
}
