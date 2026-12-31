use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use conflua_domain::VERSION;
use futures_util::stream::{self, StreamExt};
use serde_json::{json, Value};
use tokio::sync::Mutex;

const CODEX_MODEL_CACHE_TTL: Duration = Duration::from_secs(60);
const CODEX_LIST_SESSIONS_READ_CONCURRENCY: usize = 8;

use crate::codex::parsing::{
    apply_thread_envelope, canonical_session_id_key, is_no_rollout_error,
    is_thread_not_loaded_error, is_unmaterialized_thread_error, model_matches, parse_mcp_catalog,
    parse_model_list, parse_session, parse_skill_list, parse_thread_response, permission_policy,
    preview_title, same_session_id, workspace_paths_match, CODEX_SESSION_MISSING_MESSAGE,
    CODEX_SOURCE_KINDS,
};
use crate::codex::rpc::{CodexNotificationHandler, CodexStdioClient};
use crate::codex::terminal::CodexTerminalBridge;
use crate::process::https_proxy_overrides;
use crate::traits::{
    AgentRuntimeAdapter, BoxFuture, DeliveryReceipt, DeliveryRequest, InterruptResult,
    McpServerOption, ModelInfo, RuntimeError, RuntimeKind, RuntimeResult, SessionInfo,
    SessionStatus, SkillOption, SubmissionMethod,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexResumeError {
    pub code: &'static str,
    pub message: String,
    pub is_conflict: bool,
    pub outcome: Option<&'static str>,
    pub phase: &'static str,
    pub session_id: String,
    pub recovery: Option<&'static str>,
    pub unarchived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexQueueHead {
    pub id: String,
    pub client_message_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodexQueuedInput {
    pub client_message_id: String,
    pub submission_id: String,
    pub receipt: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodexQueuePage {
    pub inputs: Vec<CodexQueuedInput>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexReceivedInput {
    pub client_message_id: String,
    pub item_id: String,
    pub turn_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexInputPage {
    pub inputs: Vec<CodexReceivedInput>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CodexConfig {
    pub command: Vec<String>,
    pub cli_executable: String,
    pub conflua_url: String,
    pub timeout: Duration,
    pub permission: String,
    pub https_proxy: String,
    pub session_name_max_length: usize,
}

impl Default for CodexConfig {
    fn default() -> Self {
        Self {
            command: vec![
                "codex".into(),
                "app-server".into(),
                "--listen".into(),
                "stdio://".into(),
            ],
            cli_executable: "conflua-cli".into(),
            conflua_url: "http://127.0.0.1:9081".into(),
            timeout: Duration::from_secs(30),
            permission: "full-access".into(),
            https_proxy: String::new(),
            session_name_max_length: 40,
        }
    }
}

type ModelCacheMap = HashMap<Option<String>, (Instant, Vec<ModelInfo>)>;

/// Codex app-server JSON-RPC 2.0 runtime adapter.
pub struct CodexAdapter {
    config: CodexConfig,
    client: Mutex<Option<Arc<CodexStdioClient>>>,
    known_sessions: std::sync::Mutex<HashMap<String, SessionInfo>>,
    subscribed_threads: std::sync::Mutex<HashSet<String>>,
    model_cache: std::sync::Mutex<ModelCacheMap>,
    model_refresh_lock: Mutex<()>,
    on_notification: Option<CodexNotificationHandler>,
    effort_resolver: Option<crate::traits::ModelEffortResolver>,
}

impl CodexAdapter {
    pub fn new(config: CodexConfig) -> Self {
        Self {
            config,
            client: Mutex::new(None),
            known_sessions: std::sync::Mutex::new(HashMap::new()),
            subscribed_threads: std::sync::Mutex::new(HashSet::new()),
            model_cache: std::sync::Mutex::new(HashMap::new()),
            model_refresh_lock: Mutex::new(()),
            on_notification: None,
            effort_resolver: None,
        }
    }

    pub fn with_effort_resolver(mut self, resolver: crate::traits::ModelEffortResolver) -> Self {
        self.effort_resolver = Some(resolver);
        self
    }

    pub fn with_notification_handler(mut self, handler: CodexNotificationHandler) -> Self {
        self.on_notification = Some(handler);
        self
    }

    fn mark_subscribed(&self, thread_id: &str) {
        if let Ok(mut set) = self.subscribed_threads.lock() {
            set.insert(canonical_session_id_key(thread_id));
        }
    }

    fn clear_subscribed(&self, thread_id: &str) {
        if let Ok(mut set) = self.subscribed_threads.lock() {
            set.remove(&canonical_session_id_key(thread_id));
        }
    }

    /// Return canonical IDs of Codex threads currently subscribed/managed by this adapter.
    pub fn active_managed_session_ids(&self) -> Vec<String> {
        self.subscribed_threads
            .lock()
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn is_subscribed(&self, thread_id: &str) -> bool {
        self.subscribed_threads
            .lock()
            .ok()
            .is_some_and(|set| set.contains(&canonical_session_id_key(thread_id)))
    }

    fn remember_session(&self, info: &SessionInfo) {
        if let Ok(mut map) = self.known_sessions.lock() {
            map.insert(canonical_session_id_key(&info.id), info.clone());
        }
    }

    fn get_remembered_session(&self, thread_id: &str) -> Option<SessionInfo> {
        self.known_sessions
            .lock()
            .ok()
            .and_then(|map| map.get(&canonical_session_id_key(thread_id)).cloned())
    }

    fn forget_session(&self, thread_id: &str) {
        if let Ok(mut map) = self.known_sessions.lock() {
            map.remove(&canonical_session_id_key(thread_id));
        }
        self.clear_subscribed(thread_id);
    }

    fn clear_remembered_sessions(&self) {
        if let Ok(mut map) = self.known_sessions.lock() {
            map.clear();
        }
        if let Ok(mut set) = self.subscribed_threads.lock() {
            set.clear();
        }
        if let Ok(mut cache) = self.model_cache.lock() {
            cache.clear();
        }
    }

    fn fallback_loaded_session(&self, thread_id: &str) -> SessionInfo {
        if let Some(mut cached) = self.get_remembered_session(thread_id) {
            cached.archived = false;
            if !cached.status.is_usable() {
                cached.status = SessionStatus::Idle;
            }
            return cached;
        }
        SessionInfo {
            id: canonical_session_id_key(thread_id),
            runtime: RuntimeKind::Codex,
            provider: "openai".to_string(),
            name: "未命名会话".to_string(),
            status: SessionStatus::Idle,
            archived: false,
            model: None,
            reasoning_effort: None,
            cwd: None,
            updated_at: None,
            extra: Value::Null,
        }
    }

    fn synthesize_started_session(
        payload: &Value,
        thread_id: &str,
        max_name_length: usize,
    ) -> SessionInfo {
        let thread = payload.get("thread").unwrap_or(payload);
        let obj = thread.as_object();
        let provider = obj
            .and_then(|o| o.get("modelProvider"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("openai")
            .to_string();
        let explicit_name = obj
            .and_then(|o| o.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let name = if !explicit_name.is_empty() {
            explicit_name.to_string()
        } else if let Some(preview) = obj.and_then(|o| o.get("preview")).and_then(Value::as_str) {
            let title = preview_title(preview, max_name_length);
            if title.is_empty() {
                "未命名会话".to_string()
            } else {
                title
            }
        } else {
            "未命名会话".to_string()
        };
        let model = obj
            .and_then(|o| o.get("model"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let reasoning_effort = obj
            .and_then(|o| o.get("reasoningEffort"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let cwd = obj
            .and_then(|o| o.get("cwd"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let updated_at = obj.and_then(|o| o.get("updatedAt")).and_then(|v| {
            v.as_str()
                .map(ToOwned::to_owned)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
                .or_else(|| v.as_u64().map(|n| n.to_string()))
        });
        let mut info = SessionInfo {
            id: canonical_session_id_key(thread_id),
            runtime: RuntimeKind::Codex,
            provider,
            name,
            status: SessionStatus::Idle,
            archived: false,
            model,
            reasoning_effort,
            cwd,
            updated_at,
            extra: thread.clone(),
        };
        apply_thread_envelope(payload, &mut info);
        info
    }

    async fn ensure_client(&self) -> RuntimeResult<Arc<CodexStdioClient>> {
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
            CodexStdioClient::spawn(
                &self.config.command,
                self.config.timeout,
                env_opt,
                self.on_notification.clone(),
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

    async fn list_loaded_thread_ids(client: &CodexStdioClient) -> RuntimeResult<Vec<String>> {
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

    async fn has_loaded_thread(client: &CodexStdioClient, thread_id: &str) -> RuntimeResult<bool> {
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

    async fn list_history_threads(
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

    async fn has_thread_history(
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

    async fn read_thread_raw(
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

    async fn active_turn(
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
        Ok(info)
    }

    fn classify_rename_error(err: RuntimeError, session_id: &str) -> RuntimeError {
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

    /// Inspect whether an idle Codex thread has a FIFO queued head ready for activation,
    /// matching Python `delivery.activation_candidate`.
    pub async fn activation_candidate(
        &self,
        thread_id: &str,
    ) -> RuntimeResult<Option<CodexQueueHead>> {
        let info = self.read_thread(thread_id).await?;
        if !same_session_id(&info.id, thread_id) {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Codex session identity mismatch".into(),
            });
        }
        if info.status != SessionStatus::Idle {
            return Ok(None);
        }
        let client = self.ensure_client().await?;
        let page = client
            .call(
                "thread/queue/list",
                json!({
                    "threadId": thread_id,
                    "limit": 1,
                }),
            )
            .await?;
        let Some(data) = page.get("data").and_then(Value::as_array) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex queue list".into(),
            });
        };
        let Some(head) = data.first() else {
            return Ok(None);
        };
        let Some(head_obj) = head.as_object() else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Invalid Codex queue head".into(),
            });
        };
        let Some(id) = head_obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Invalid Codex queue head".into(),
            });
        };
        let client_message_id = head_obj
            .get("clientUserMessageId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        Ok(Some(CodexQueueHead {
            id: id.to_string(),
            client_message_id,
        }))
    }

    /// Activate a queued Codex submission via `thread/queue/start`, returning the started turn ID,
    /// matching Python `delivery.activate_queued_submission`.
    pub async fn activate_queued_submission(
        &self,
        thread_id: &str,
        queued_submission_id: &str,
    ) -> RuntimeResult<String> {
        let client = self.ensure_client().await?;
        let result = client
            .call(
                "thread/queue/start",
                json!({
                    "threadId": thread_id,
                    "queuedSubmissionId": queued_submission_id,
                }),
            )
            .await?;
        let Some(turn_id) = result
            .get("turn")
            .and_then(Value::as_object)
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing started Codex turn identity".into(),
            });
        };
        Ok(turn_id.to_string())
    }

    /// Read a page of queued Codex submissions via `thread/queue/list`, returning only entries
    /// carrying a non-empty `clientUserMessageId` with `input` stripped from receipt metadata,
    /// matching Python `delivery.read_queue_page`.
    pub async fn read_queue_page(
        &self,
        thread_id: &str,
        cursor: Option<&str>,
    ) -> RuntimeResult<CodexQueuePage> {
        let client = self.ensure_client().await?;
        let page = client
            .call(
                "thread/queue/list",
                json!({
                    "threadId": thread_id,
                    "cursor": cursor,
                    "limit": 100,
                }),
            )
            .await?;
        let Some(data) = page.get("data").and_then(Value::as_array) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex queue page".into(),
            });
        };
        let mut inputs = Vec::new();
        for row in data {
            let Some(obj) = row.as_object() else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex queued input".into(),
                });
            };
            let Some(submission_id) = obj
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex queued input".into(),
                });
            };
            let client_message_id = match obj.get("clientUserMessageId") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
                _ => {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex queued client identity".into(),
                    });
                }
            };
            if let Some(cid) = client_message_id {
                let mut metadata = serde_json::Map::new();
                for (k, v) in obj {
                    if k != "input" {
                        metadata.insert(k.clone(), v.clone());
                    }
                }
                inputs.push(CodexQueuedInput {
                    client_message_id: cid,
                    submission_id: submission_id.to_string(),
                    receipt: Value::Object(metadata),
                });
            }
        }
        let next_cursor = match page.get("nextCursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(next)) if !next.is_empty() && Some(next.as_str()) != cursor => {
                Some(next.clone())
            }
            _ => {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex queue pagination cursor".into(),
                });
            }
        };
        Ok(CodexQueuePage {
            inputs,
            next_cursor,
        })
    }

    /// Read a page of received user inputs via `thread/items/list` with automatic `-32601`
    /// fallback to `thread/turns/list`, preserving `"items:<cursor>"` / `"turns:<cursor>"`
    /// cursor prefixes, matching Python `delivery.read_input_page`.
    pub async fn read_input_page(
        &self,
        thread_id: &str,
        cursor: Option<&str>,
    ) -> RuntimeResult<CodexInputPage> {
        let (mut source, mut raw_cursor): (&str, Option<&str>) = match cursor {
            None => ("items", None),
            Some(tagged) => {
                let Some((prefix, rest)) = tagged.split_once(':') else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex input history cursor".into(),
                    });
                };
                if !matches!(prefix, "items" | "turns") || rest.is_empty() {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex input history cursor".into(),
                    });
                }
                (prefix, Some(rest))
            }
        };

        let client = self.ensure_client().await?;
        let page = if source == "items" {
            match client
                .call(
                    "thread/items/list",
                    json!({
                        "threadId": thread_id,
                        "cursor": raw_cursor,
                        "limit": 100,
                        "sortDirection": "desc",
                    }),
                )
                .await
            {
                Ok(val) => val,
                Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                    source = "turns";
                    raw_cursor = None;
                    client
                        .call(
                            "thread/turns/list",
                            json!({
                                "threadId": thread_id,
                                "cursor": raw_cursor,
                                "limit": 100,
                                "sortDirection": "desc",
                                "itemsView": "full",
                            }),
                        )
                        .await
                        .map_err(|err| Self::classify_input_history_error(err, thread_id))?
                }
                Err(err) => return Err(Self::classify_input_history_error(err, thread_id)),
            }
        } else {
            client
                .call(
                    "thread/turns/list",
                    json!({
                        "threadId": thread_id,
                        "cursor": raw_cursor,
                        "limit": 100,
                        "sortDirection": "desc",
                        "itemsView": "full",
                    }),
                )
                .await
                .map_err(|err| Self::classify_input_history_error(err, thread_id))?
        };

        let Some(data) = page.get("data").and_then(Value::as_array) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex input history page".into(),
            });
        };

        let mut rows: Vec<(Option<&Value>, &Value)> = Vec::new();
        if source == "turns" {
            for turn in data {
                let Some(turn_obj) = turn.as_object() else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex history turn".into(),
                    });
                };
                let Some(items) = turn_obj.get("items").and_then(Value::as_array) else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex history turn".into(),
                    });
                };
                let turn_id_val = turn_obj.get("id");
                for item in items {
                    rows.push((turn_id_val, item));
                }
            }
        } else {
            for row in data {
                let Some(row_obj) = row.as_object() else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex history item".into(),
                    });
                };
                let Some(item) = row_obj.get("item") else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex history item".into(),
                    });
                };
                rows.push((row_obj.get("turnId"), item));
            }
        }

        let mut inputs = Vec::new();
        for (turn_id_val, item_val) in rows {
            let Some(item) = item_val.as_object() else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex history item".into(),
                });
            };
            if item.get("type").and_then(Value::as_str) != Some("userMessage") {
                continue;
            }
            let raw_client_id = item.get("clientId");
            let is_absent_client_id = matches!(
                raw_client_id,
                None | Some(Value::Null) | Some(Value::Bool(false))
            ) || matches!(raw_client_id, Some(Value::String(s)) if s.is_empty());
            if is_absent_client_id {
                continue;
            }
            let client_message_id = raw_client_id
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let item_id = item
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let turn_id = turn_id_val
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let (Some(client_message_id), Some(item_id), Some(turn_id)) =
                (client_message_id, item_id, turn_id)
            else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Incomplete Codex input identity".into(),
                });
            };
            inputs.push(CodexReceivedInput {
                client_message_id: client_message_id.to_string(),
                item_id: item_id.to_string(),
                turn_id: turn_id.to_string(),
            });
        }

        let next_cursor = match page.get("nextCursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(next)) if !next.is_empty() => Some(format!("{source}:{next}")),
            _ => {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex input history cursor".into(),
                });
            }
        };

        Ok(CodexInputPage {
            inputs,
            next_cursor,
        })
    }

    fn classify_input_history_error(err: RuntimeError, thread_id: &str) -> RuntimeError {
        match &err {
            RuntimeError::RpcRejected { code: -32601, .. } => RuntimeError::SessionUnavailable {
                runtime: "codex".into(),
                message: "Codex input history methods are unsupported".into(),
            },
            _ if is_thread_not_loaded_error(&err, thread_id)
                || is_unmaterialized_thread_error(&err)
                || is_no_rollout_error(&err) =>
            {
                RuntimeError::SessionUnavailable {
                    runtime: "codex".into(),
                    message: format!("Codex session input history unavailable: {err}"),
                }
            }
            _ => err,
        }
    }

    /// Persist a single Codex config key via `config/batchWrite`.
    pub async fn write_config(&self, key_path: &str, value: Value) -> RuntimeResult<()> {
        let client = self.ensure_client().await?;
        let res = client
            .call(
                "config/batchWrite",
                json!({
                    "edits": [{
                        "keyPath": key_path,
                        "value": value,
                        "mergeStrategy": "replace"
                    }]
                }),
            )
            .await?;
        if res.get("status").and_then(Value::as_str) != Some("ok") {
            return Err(RuntimeError::Configuration {
                runtime: "codex".into(),
                message: format!("Codex settings write was overridden for {key_path}"),
            });
        }
        Ok(())
    }

    pub async fn list_skills(
        &self,
        workspace_path: &str,
        force_reload: bool,
    ) -> RuntimeResult<Vec<SkillOption>> {
        let client = self.ensure_client().await?;
        let payload = client
            .call(
                "skills/list",
                json!({
                    "cwds": [workspace_path],
                    "forceReload": force_reload
                }),
            )
            .await?;
        Ok(parse_skill_list(&payload))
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

    fn cached_models_for(&self, key: &Option<String>) -> Option<Vec<ModelInfo>> {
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

    /// Delete a queued Codex submission via `thread/queue/delete`, matching Python
    /// `delivery.delete_queued_submission`.
    pub async fn delete_queued_submission(
        &self,
        thread_id: &str,
        queued_submission_id: &str,
    ) -> RuntimeResult<bool> {
        let client = self.ensure_client().await?;
        let result = client
            .call(
                "thread/queue/delete",
                json!({
                    "threadId": thread_id,
                    "queuedSubmissionId": queued_submission_id,
                }),
            )
            .await?;
        let Some(deleted) = result.get("deleted").and_then(Value::as_bool) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex queue deletion result".into(),
            });
        };
        Ok(deleted)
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

    fn classify_model_update_error(err: RuntimeError, attempted: bool) -> RuntimeError {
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

    async fn resume_load(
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

    async fn unarchive_and_load(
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
    async fn align_effort_after_resume(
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

    async fn unarchive_and_load_structured(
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

    async fn resume_load_structured(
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

    async fn confirm_interrupt(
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

    async fn confirm_closed(client: &CodexStdioClient, thread_id: &str) -> RuntimeResult<()> {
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

    async fn handle_close_rejection(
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

    async fn steer_fallback_allowed(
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

    async fn enqueue_or_steer(
        &self,
        client: &CodexStdioClient,
        request: &DeliveryRequest,
    ) -> RuntimeResult<DeliveryReceipt> {
        let text = request.render_text_with_skill_prefix("$");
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn write_stub_script(dir: &std::path::Path, name: &str, body: &str) -> String {
        let script = dir.join(name);
        let wrapped = format!(
            "import sys\nsys.stdin.reconfigure(encoding=\"utf-8\", errors=\"strict\")\nsys.stdout.reconfigure(encoding=\"utf-8\", errors=\"strict\")\n{body}"
        );
        fs::write(&script, wrapped).unwrap();
        script.display().to_string()
    }

    fn write_stub_codex(dir: &std::path::Path) -> String {
        write_stub_script(
            dir,
            "stub_codex.py",
            r#"import json, sys, time
turn_interrupted = False
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        assert params.get("capabilities", {}).get("experimentalApi") is True
        sys.stdout.write("NON-JSON BANNER LINE\n")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"serverInfo":{"name":"stub-codex"},"unknownField":42}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/list":
        if params.get("archived"):
            data = []
        else:
            data = [{"id":"th-1","modelProvider":"openai","status":{"type":"idle"},"cwd":"/tmp/ws","preview":"Hello\n\nchannelId:ch1 messageSeq:1 sender:u recipient:a","extra":True}]
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":data,"nextCursor":None}}) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":["th-1"],"nextCursor":None}}) + "\n")
    elif method == "thread/read":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"thread":{"id":"th-1","modelProvider":"openai","status":{"type":"active"},"cwd":"/tmp/ws","preview":"Hello\n\nchannelId:ch1 messageSeq:1 sender:u recipient:a"}}}) + "\n")
    elif method == "thread/turns/list":
        st = "interrupted" if turn_interrupted else "inProgress"
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[{"id":"turn-7","status":st}]}}) + "\n")
    elif method == "model/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[{"id":"gpt-5.4","displayName":"GPT 5.4","isDefault":True,"supportedReasoningEfforts":["low","high"]}]}}) + "\n")
    elif method == "thread/queue/add":
        cid = params.get("clientUserMessageId")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"queuedSubmission":{"id":"qs-99","clientUserMessageId":cid,"futureField":"ok"}}}) + "\n")
    elif method == "turn/steer":
        assert params.get("expectedTurnId") == "turn-7"
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"turnId":"turn-7","ok":True}}) + "\n")
    elif method == "turn/interrupt":
        assert params.get("turnId") == "turn-7"
        turn_interrupted = True
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"interrupted":True}}) + "\n")
    elif method == "config/batchWrite":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"status":"ok"}}) + "\n")
    elif method == "slow/method":
        time.sleep(2.0)
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
        )
    }

    #[tokio::test]
    async fn codex_adapter_full_lifecycle_tolerance_and_timeout() {
        let dir = tempdir().unwrap();
        let script = write_stub_codex(dir.path());
        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        });

        let sessions = adapter.list_sessions(Some("/tmp/ws")).await.unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].name, "Hello");
        assert_eq!(sessions[0].status, SessionStatus::Active);

        let models = adapter.list_models(None).await.unwrap();
        assert_eq!(models[0].model_id, "gpt-5.4");

        let req = DeliveryRequest {
            delivery_id: "d1".into(),
            channel_id: "ch1".into(),
            message_seq: 1,
            sender: "u1".into(),
            recipient: "a1".into(),
            target_session_id: "th-1".into(),
            client_message_id: "cm-1".into(),
            workspace_path: "/tmp/ws".into(),
            content: "ping".into(),
            refer_message_seq: None,
            capabilities: vec![],
            images: vec![],
            steer_if_active: false,
            preferred_reasoning_effort: None,
        };
        let queued = adapter.deliver(&req).await.unwrap();
        assert_eq!(queued.method, SubmissionMethod::Queue);
        assert_eq!(queued.submission_id, "qs-99");

        let steered = adapter
            .deliver(&DeliveryRequest {
                steer_if_active: true,
                ..req
            })
            .await
            .unwrap();
        assert_eq!(steered.method, SubmissionMethod::Steer);
        assert_eq!(steered.submission_id, "turn-7");

        let intr = adapter.interrupt("th-1").await.unwrap();
        assert!(intr.interrupted);
        assert_eq!(intr.detail.as_deref(), Some("turn-7"));

        adapter
            .write_config("model", json!("gpt-5.4"))
            .await
            .unwrap();

        let client = adapter.ensure_client().await.unwrap();
        let err = client
            .call_with_timeout("slow/method", json!({}), Duration::from_millis(80))
            .await
            .unwrap_err();
        assert!(matches!(err, RuntimeError::Timeout { .. }));

        adapter.shutdown().await;
    }

    #[tokio::test]
    async fn create_session_succeeds_and_falls_back_when_thread_read_reports_no_rollout() {
        let dir = tempdir().unwrap();
        let script = write_stub_script(
            dir.path(),
            "stub_no_rollout_create.py",
            r#"import json, sys
tid_full = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb"
tid_minimal = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bc"
loaded = []
start_calls = 0

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/start":
        start_calls += 1
        assert params.get("cwd") == "/tmp/project"
        assert params.get("approvalPolicy") == "never"
        assert params.get("sandbox") == "danger-full-access"
        assert params.get("model") == "group/free"
        assert params.get("config") == {"model_reasoning_effort": "high"}
        if start_calls == 1:
            loaded.append(tid_full)
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "model": "free",
                    "modelProvider": "group",
                    "reasoningEffort": "high",
                    "cwd": "/tmp/project",
                    "thread": {
                        "id": tid_full,
                        "modelProvider": "group",
                        "model": "free",
                        "cwd": "/tmp/project",
                        "status": {"type": "idle"},
                        "preview": ""
                    }
                }
            }) + "\n")
        else:
            loaded.append(tid_minimal)
            # Minimal thread payload omitting status so create_session probes thread/read,
            # which fails with "no rollout found" and must gracefully fall back.
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "model": "group/free",
                    "modelProvider": "openai",
                    "reasoningEffort": "high",
                    "cwd": "/tmp/project",
                    "thread": {
                        "id": tid_minimal,
                        "modelProvider": "openai",
                        "preview": ""
                    }
                }
            }) + "\n")
    elif method == "thread/read":
        tid = params.get("threadId")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
        }) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":loaded,"nextCursor":None}}) + "\n")
    elif method == "thread/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[],"nextCursor":None}}) + "\n")
    elif method == "thread/settings/update":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "malformed/error":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"error":{"message":"missing code"}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
        );

        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        });

        // Case 1: Full thread/start payload (plus top-level reasoningEffort fallback).
        let created = adapter
            .create_session("/tmp/project", Some("group/free"), Some("high"))
            .await
            .unwrap();
        assert_eq!(created.id, "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb");
        assert_eq!(created.provider, "group");
        assert_eq!(created.model.as_deref(), Some("free"));
        assert_eq!(created.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(created.status, SessionStatus::Idle);

        // Subsequent read_thread right after thread/start must succeed even when thread/read returns
        // "no rollout found", because thread/loaded/list confirms the thread is loaded.
        let read_back = adapter.read_thread(&created.id).await.unwrap();
        assert_eq!(read_back.id, created.id);
        assert_eq!(read_back.status, SessionStatus::Idle);
        assert_eq!(read_back.model.as_deref(), Some("free"));
        assert_eq!(read_back.reasoning_effort.as_deref(), Some("high"));

        // Case 2: Minimal thread/start payload triggers thread/read -> "no rollout found" -> falls back.
        let created_minimal = adapter
            .create_session("/tmp/project", Some("group/free"), Some("high"))
            .await
            .unwrap();
        assert_eq!(created_minimal.id, "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bc");
        assert_eq!(created_minimal.model.as_deref(), Some("group/free"));
        assert_eq!(created_minimal.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(created_minimal.status, SessionStatus::Idle);

        // list_sessions must still surface both loaded empty threads for the matching cwd.
        let listed = adapter.list_sessions(Some("/tmp/project")).await.unwrap();
        let ids: HashSet<String> = listed.into_iter().map(|s| s.id).collect();
        assert!(ids.contains("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb"));
        assert!(ids.contains("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bc"));

        // Updating model on a freshly-created loaded empty thread when thread/settings/update
        // returns `{}` and thread/read returns "no rollout found" must succeed using loaded fallback.
        let updated = adapter
            .update_session_model_with_cwd(
                &created.id,
                Some("/tmp/project"),
                Some("gpt-5.4"),
                Some("medium"),
            )
            .await
            .unwrap();
        assert_eq!(updated.id, created.id);
        assert_eq!(updated.model.as_deref(), Some("gpt-5.4"));
        assert_eq!(updated.reasoning_effort.as_deref(), Some("medium"));

        // Malformed JSON-RPC error envelopes must surface as Disconnected (uncertain), not RpcRejected.
        let client = adapter.ensure_client().await.unwrap();
        let malformed_err = client.call("malformed/error", json!({})).await.unwrap_err();
        assert!(matches!(malformed_err, RuntimeError::Disconnected { .. }));

        // Reading a genuinely non-existent unloaded thread must still fail as SessionUnavailable.
        let missing_err = adapter
            .read_thread("7cd36616-428c-42e4-aa71-0829d189800d")
            .await
            .unwrap_err();
        assert!(matches!(
            missing_err,
            RuntimeError::SessionUnavailable { .. }
        ));

        adapter.shutdown().await;
    }

    #[tokio::test]
    async fn close_session_matches_python_no_rollout_and_archive_semantics() {
        let dir = tempdir().unwrap();
        let script = write_stub_script(
            dir.path(),
            "stub_close_semantics.py",
            r#"import json, sys

state = {
    "loaded": ["empty-live-id", "persisted-id", "refused-live-id", "still-loaded-id"],
    "unarchived": ["persisted-id"],
    "archived": ["already-archived-id"],
}

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/archive":
        tid = params.get("threadId")
        if tid == "empty-live-id":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        elif tid == "missing-id":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        elif tid == "already-archived-id":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        elif tid == "refused-live-id":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": "cannot archive active thread"}
            }) + "\n")
        elif tid == "persisted-id":
            if tid in state["loaded"]:
                state["loaded"].remove(tid)
            if tid in state["unarchived"]:
                state["unarchived"].remove(tid)
            if tid not in state["archived"]:
                state["archived"].append(tid)
            sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
        else:
            sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":state["loaded"],"nextCursor":None}}) + "\n")
    elif method == "thread/list":
        bucket = state["archived"] if params.get("archived") else state["unarchived"]
        rows = [{"id": tid, "modelProvider": "openai", "status": {"type": "notLoaded"}} for tid in bucket]
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":rows,"nextCursor":None}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
        );

        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        });

        // 1. Loaded unpersisted empty thread returning "no rollout found" -> classified as
        // SessionUnavailable with "no rollout found" (matching Python code="session_not_found").
        let empty_err = adapter.close_session("empty-live-id").await.unwrap_err();
        match &empty_err {
            RuntimeError::SessionUnavailable { message, .. } => {
                assert!(
                    message.to_ascii_lowercase().contains("no rollout found"),
                    "expected no rollout found token in: {message}"
                );
                assert!(message.contains("尚未持久化且无法归档"));
            }
            other => panic!("expected SessionUnavailable for empty-live-id, got {other:?}"),
        }

        // 2. Unloaded missing thread returning "no rollout found" -> SessionUnavailable (not found).
        let missing_err = adapter.close_session("missing-id").await.unwrap_err();
        match &missing_err {
            RuntimeError::SessionUnavailable { message, .. } => {
                assert!(
                    message.to_ascii_lowercase().contains("not found"),
                    "expected not found token in: {message}"
                );
            }
            other => panic!("expected SessionUnavailable for missing-id, got {other:?}"),
        }

        // 3. Already-archived unloaded thread returning "no rollout found" -> idempotently Ok(()).
        adapter.close_session("already-archived-id").await.unwrap();

        // 4. Persisted live thread archives cleanly and confirms unloaded + archived.
        adapter.close_session("persisted-id").await.unwrap();

        // 5. Loaded thread refused for a non-rollout reason -> RpcRejected (not classified as not_found).
        let refused_err = adapter.close_session("refused-live-id").await.unwrap_err();
        match &refused_err {
            RuntimeError::RpcRejected { message, .. } => {
                assert!(!message.to_ascii_lowercase().contains("no rollout found"));
                assert!(!message.to_ascii_lowercase().contains("not found"));
            }
            other => panic!("expected RpcRejected for refused-live-id, got {other:?}"),
        }

        // 6. Archive returns Ok({}) but thread remains in thread/loaded/list -> SubmissionUnknown.
        let unconfirmed_err = adapter.close_session("still-loaded-id").await.unwrap_err();
        assert!(matches!(
            unconfirmed_err,
            RuntimeError::SubmissionUnknown { .. }
        ));

        adapter.shutdown().await;
    }

    #[tokio::test]
    async fn resume_thread_unarchives_archived_thread_and_handles_missing_thread() {
        let dir = tempdir().unwrap();
        let script = write_stub_script(
            dir.path(),
            "stub_resume_semantics.py",
            r#"import json, sys

archived_id = "0194f1c1-1111-7000-8000-000000000004"
missing_id = "0194f1c1-1111-7000-8000-000000000009"
unarchived = set()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/read":
        tid = params.get("threadId")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
        }) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[],"nextCursor":None}}) + "\n")
    elif method == "thread/list":
        if params.get("archived") and archived_id not in unarchived:
            rows = [{"id": archived_id, "modelProvider": "openai", "status": {"type": "notLoaded"}}]
        else:
            rows = []
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":rows,"nextCursor":None}}) + "\n")
    elif method == "thread/unarchive":
        tid = params.get("threadId")
        assert tid == archived_id
        unarchived.add(tid)
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"thread": {"id": tid, "modelProvider": "openai", "status": {"type": "notLoaded"}, "name": "Archived Worker"}}
        }) + "\n")
    elif method == "thread/resume":
        tid = params.get("threadId")
        assert tid in unarchived
        assert params.get("excludeTurns") is True
        assert params.get("sandbox") == "danger-full-access"
        assert "sandboxPolicy" not in params
        assert "mcpServers" not in params
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "reasoningEffort": "medium",
                "thread": {
                    "id": tid,
                    "modelProvider": "openai",
                    "name": "Archived Worker",
                    "status": {"type": "idle"},
                    "model": "gpt-5.4",
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
        );

        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        });

        let resumed = adapter
            .resume_thread("0194f1c1-1111-7000-8000-000000000004", "/tmp/ws")
            .await
            .unwrap();
        assert_eq!(resumed.id, "0194f1c1-1111-7000-8000-000000000004");
        assert_eq!(resumed.status, SessionStatus::Idle);
        assert_eq!(resumed.name, "Archived Worker");
        assert_eq!(resumed.reasoning_effort.as_deref(), Some("medium"));

        let missing = adapter
            .resume_thread("0194f1c1-1111-7000-8000-000000000009", "/tmp/ws")
            .await
            .unwrap_err();
        assert!(matches!(missing, RuntimeError::SessionUnavailable { .. }));

        adapter.shutdown().await;
    }

    #[tokio::test]
    async fn rename_session_reuses_persistent_client_handles_unpersisted_and_rejects_archived() {
        let dir = tempdir().unwrap();
        let script = write_stub_script(
            dir.path(),
            "stub_rename_session.py",
            r#"import json, sys

unpersisted_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f1"
persisted_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f2"
archived_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f3"
missing_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f4"
names = {persisted_id: "Old Name"}
loaded = []
init_count = 0

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        init_count += 1
        assert init_count == 1, "must reuse persistent client"
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/start":
        loaded.append(unpersisted_id)
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "model": "gpt-5.4",
                "modelProvider": "openai",
                "cwd": "/tmp/ws",
                "thread": {
                    "id": unpersisted_id,
                    "modelProvider": "openai",
                    "model": "gpt-5.4",
                    "cwd": "/tmp/ws",
                    "status": {"type": "idle"},
                    "preview": ""
                }
            }
        }) + "\n")
    elif method == "thread/list":
        if params.get("archived"):
            rows = [{"id": archived_id, "modelProvider": "openai", "status": {"type": "notLoaded"}}]
        else:
            rows = [{"id": persisted_id, "modelProvider": "openai", "status": {"type": "idle"}}]
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":rows,"nextCursor":None}}) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":loaded,"nextCursor":None}}) + "\n")
    elif method == "thread/name/set":
        tid = params.get("threadId")
        if tid == missing_id:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        else:
            names[tid] = params.get("name")
            sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "thread/read":
        tid = params.get("threadId")
        if tid == unpersisted_id:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        elif tid == persisted_id:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "thread": {
                        "id": persisted_id,
                        "modelProvider": "openai",
                        "status": {"type": "idle"},
                        "name": names[persisted_id],
                        "cwd": "/tmp/ws"
                    }
                }
            }) + "\n")
        else:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
        );

        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        });

        // 1. Freshly-started unpersisted thread where thread/read returns "no rollout found":
        // rename must succeed over the same persistent client and update cached name.
        let created = adapter
            .create_session("/tmp/ws", Some("gpt-5.4"), None)
            .await
            .unwrap();
        let renamed_unpersisted = adapter
            .rename_session(&created.id, "新建未落盘重命名")
            .await
            .unwrap();
        assert_eq!(renamed_unpersisted.id, created.id);
        assert_eq!(renamed_unpersisted.name, "新建未落盘重命名");
        let reread = adapter.read_thread(&created.id).await.unwrap();
        assert_eq!(reread.name, "新建未落盘重命名");

        // 2. Persisted thread renames and confirms via thread/read.
        let renamed_persisted = adapter
            .rename_session("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f2", "持久化新名称")
            .await
            .unwrap();
        assert_eq!(renamed_persisted.name, "持久化新名称");

        // 3. Archived thread is rejected before calling thread/name/set.
        let archived_err = adapter
            .rename_session("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f3", "Denied")
            .await
            .unwrap_err();
        match archived_err {
            RuntimeError::RpcRejected { code, message, .. } => {
                assert_eq!(code, -32600);
                assert!(message.contains("已归档"));
            }
            other => panic!("expected RpcRejected for archived rename, got {other:?}"),
        }

        // 4. Missing thread maps "no rollout found" to SessionUnavailable.
        let missing_err = adapter
            .rename_session("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f4", "Ghost")
            .await
            .unwrap_err();
        assert!(matches!(
            missing_err,
            RuntimeError::SessionUnavailable { .. }
        ));

        adapter.shutdown().await;
    }

    #[tokio::test]
    async fn codex_queue_activation_and_input_receipt_rpc_roundtrip() {
        let dir = tempdir().unwrap();
        let script = write_stub_script(
            dir.path(),
            "stub_queue_and_inputs.py",
            r#"import json, sys

thread_status = {"th-idle": "idle", "th-busy": "active", "th-fallback": "idle"}

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/read":
        tid = params.get("threadId")
        st = thread_status.get(tid, "idle")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "thread": {
                    "id": tid,
                    "modelProvider": "openai",
                    "status": {"type": st},
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    elif method == "thread/queue/list":
        if params.get("limit") == 1:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [{"id": "qs-head-1", "clientUserMessageId": "cm-1", "input": [{"type": "text", "text": "hi"}]}],
                    "nextCursor": None
                }
            }) + "\n")
        else:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [
                        {"id": "qs-native", "input": [{"type": "text", "text": "skip"}]},
                        {"id": "qs-head-1", "clientUserMessageId": "cm-1", "input": [{"type": "text", "text": "secret"}], "extraMeta": "ok"}
                    ],
                    "nextCursor": "q-next"
                }
            }) + "\n")
    elif method == "thread/queue/start":
        assert params.get("threadId") == "th-idle"
        assert params.get("queuedSubmissionId") == "qs-head-1"
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"turn": {"id": "turn-started-42"}}
        }) + "\n")
    elif method == "thread/items/list":
        tid = params.get("threadId")
        if tid == "th-fallback":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32601, "message": "thread/items/list is not supported yet"}
            }) + "\n")
        else:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [
                        {"turnId": "t1", "item": {"type": "userMessage", "clientId": "cm-1", "id": "item-1"}},
                        {"turnId": "t1", "item": {"type": "userMessage", "id": "item-no-client"}},
                        {"turnId": "t1", "item": {"type": "agentMessage", "id": "reply-1"}}
                    ],
                    "nextCursor": "older-items"
                }
            }) + "\n")
    elif method == "thread/turns/list":
        assert params.get("itemsView") == "full"
        cur = params.get("cursor")
        if cur is None:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [{
                        "id": "turn-fb-1",
                        "items": [
                            {"type": "userMessage", "clientId": "cm-fb", "id": "item-fb"},
                            {"type": "agentMessage", "id": "reply-fb"}
                        ]
                    }],
                    "nextCursor": "older-turns"
                }
            }) + "\n")
        else:
            assert cur == "older-turns"
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"data": [], "nextCursor": None}
            }) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
        );

        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        });

        // 1. activation_candidate: None when active, Some(head) when idle.
        assert!(adapter
            .activation_candidate("th-busy")
            .await
            .unwrap()
            .is_none());
        let head = adapter
            .activation_candidate("th-idle")
            .await
            .unwrap()
            .expect("expected idle queue head");
        assert_eq!(
            head,
            CodexQueueHead {
                id: "qs-head-1".into(),
                client_message_id: Some("cm-1".into()),
            }
        );

        // 2. activate_queued_submission returns started turn ID.
        let turn_id = adapter
            .activate_queued_submission("th-idle", "qs-head-1")
            .await
            .unwrap();
        assert_eq!(turn_id, "turn-started-42");

        // 3. read_queue_page strips `input` and keeps only entries with clientUserMessageId.
        let qpage = adapter.read_queue_page("th-idle", None).await.unwrap();
        assert_eq!(qpage.next_cursor.as_deref(), Some("q-next"));
        assert_eq!(qpage.inputs.len(), 1);
        assert_eq!(qpage.inputs[0].client_message_id, "cm-1");
        assert_eq!(qpage.inputs[0].submission_id, "qs-head-1");
        assert!(qpage.inputs[0].receipt.get("input").is_none());
        assert_eq!(qpage.inputs[0].receipt.get("extraMeta"), Some(&json!("ok")));

        // 4. read_input_page via thread/items/list tags cursor with `items:`.
        let ipage = adapter.read_input_page("th-idle", None).await.unwrap();
        assert_eq!(ipage.next_cursor.as_deref(), Some("items:older-items"));
        assert_eq!(
            ipage.inputs,
            vec![CodexReceivedInput {
                client_message_id: "cm-1".into(),
                item_id: "item-1".into(),
                turn_id: "t1".into(),
            }]
        );

        // 5. read_input_page falls back from -32601 thread/items/list to thread/turns/list
        // and continues tagged `turns:` cursor directly on thread/turns/list.
        let fb_page = adapter
            .read_input_page("th-fallback", Some("items:stale"))
            .await
            .unwrap();
        assert_eq!(fb_page.next_cursor.as_deref(), Some("turns:older-turns"));
        assert_eq!(
            fb_page.inputs,
            vec![CodexReceivedInput {
                client_message_id: "cm-fb".into(),
                item_id: "item-fb".into(),
                turn_id: "turn-fb-1".into(),
            }]
        );
        let fb_page2 = adapter
            .read_input_page("th-fallback", fb_page.next_cursor.as_deref())
            .await
            .unwrap();
        assert!(fb_page2.inputs.is_empty());
        assert!(fb_page2.next_cursor.is_none());

        // 6. Invalid cursor is rejected locally without RPC.
        let bad_cursor = adapter
            .read_input_page("th-idle", Some("untagged"))
            .await
            .unwrap_err();
        assert!(matches!(bad_cursor, RuntimeError::Disconnected { .. }));

        adapter.shutdown().await;
    }

    #[tokio::test]
    async fn ensure_stream_ready_backfills_history_subscribes_once_and_merges_live_notifications() {
        use crate::terminal::{
            TerminalActivityEvent, TerminalHub, TerminalStepKind, TerminalTurnStatus,
        };

        let dir = tempdir().unwrap();
        let script = write_stub_script(
            dir.path(),
            "stub_stream_backfill.py",
            r#"import json, sys

tid = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3aa"
tid_unmat = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3ab"
tid_missing = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3ac"
resume_calls = 0
turns_calls = 0

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/read":
        req_tid = params.get("threadId")
        if req_tid == tid_missing:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"thread not loaded: {req_tid}"}
            }) + "\n")
        else:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "thread": {
                        "id": req_tid,
                        "modelProvider": "openai",
                        "status": {"type": "active" if req_tid == tid else "idle"},
                        "cwd": "/tmp/ws"
                    }
                }
            }) + "\n")
    elif method == "thread/resume":
        assert params.get("excludeTurns") is True
        if params.get("threadId") == tid:
            resume_calls += 1
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "thread": {
                    "id": params.get("threadId"),
                    "modelProvider": "openai",
                    "status": {"type": "active" if params.get("threadId") == tid else "idle"},
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    elif method == "thread/turns/list":
        req_tid = params.get("threadId")
        assert params.get("sortDirection") == "desc"
        assert params.get("itemsView") == "full"
        if req_tid == tid_unmat:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {
                    "code": -32600,
                    "message": f"thread {req_tid} is not materialized yet; thread/turns/list is unavailable before first user message"
                }
            }) + "\n")
        else:
            turns_calls += 1
            # Return newest-first (desc): turn-3 (inProgress), turn-2 (completed), turn-1 (completed)
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [
                        {
                            "id": "turn-3",
                            "status": "inProgress",
                            "items": [
                                {"type": "userMessage", "content": [{"type": "text", "text": "third prompt"}]},
                                {"type": "commandExecution", "id": "cmd-3", "status": "inProgress", "command": "cargo test"}
                            ]
                        },
                        {
                            "id": "turn-2",
                            "status": "completed",
                            "items": [
                                {"type": "userMessage", "content": [{"type": "text", "text": "second prompt"}]},
                                {"type": "agentMessage", "id": "a2", "text": "second reply"}
                            ]
                        },
                        {
                            "id": "turn-1",
                            "status": "completed",
                            "items": [
                                {"type": "userMessage", "content": [{"type": "text", "text": "first prompt"}]},
                                {"type": "agentMessage", "id": "a1", "text": "first reply"}
                            ]
                        }
                    ]
                }
            }) + "\n")
    elif method == "test/emit_live":
        # Push live notifications continuing turn-3 without explicit turnId, then finish turn-3.
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/completed",
            "params": {
                "threadId": tid,
                "item": {
                    "type": "commandExecution",
                    "id": "cmd-3",
                    "command": "cargo test",
                    "exitCode": 0,
                    "durationMs": 42,
                    "aggregatedOutput": "ok"
                }
            }
        }) + "\n")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/agentMessage/delta",
            "params": {"threadId": tid, "itemId": "a3", "delta": "all green"}
        }) + "\n")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "method": "turn/completed",
            "params": {"threadId": tid, "turn": {"id": "turn-3", "status": "completed", "durationMs": 100}}
        }) + "\n")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"resumeCalls":resume_calls,"turnsCalls":turns_calls}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
        );

        let hub = Arc::new(TerminalHub::default());
        let bridge = Arc::new(CodexTerminalBridge::new(Arc::clone(&hub)));
        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        })
        .with_notification_handler(bridge.notification_handler());

        let tid = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3aa";
        // Cold client must degrade gracefully without spawning or failing.
        adapter.ensure_stream_ready(tid, &bridge).await.unwrap();
        assert!(hub.subscribe_events(tid).unwrap().initial_events.is_empty());

        // Once the shared Codex client is running, ensure_stream_ready backfills recent turns.
        adapter.verify_connection().await.unwrap();
        adapter.ensure_stream_ready(tid, &bridge).await.unwrap();

        // Backfilled events must be in forward chronological order (turn-1 -> turn-2 -> turn-3),
        // with turn-1 & turn-2 finished and turn-3 open.
        let initial = hub.subscribe_events(tid).unwrap().initial_events.clone();
        let turn_starts: Vec<String> = initial
            .iter()
            .filter_map(|e| match e {
                TerminalActivityEvent::TurnStarted { turn_id, .. } => Some(turn_id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(turn_starts, vec!["turn-1", "turn-2", "turn-3"]);
        assert!(initial.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::StepStarted {
                turn_id,
                item_id,
                kind: TerminalStepKind::Command,
                ..
            } if turn_id == "turn-3" && item_id == "cmd-3"
        )));
        assert!(!initial.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::TurnFinished { turn_id, .. } if turn_id == "turn-3"
        )));

        // Second ensure_stream_ready must be idempotent (already subscribed + hub already seeded).
        adapter.ensure_stream_ready(tid, &bridge).await.unwrap();

        // Trigger live notifications on the same stdio stream and verify they attach to turn-3
        // and cleanly close turn-3 (auto-closing open assistant delta a3 before TurnFinished).
        let mut live_sub = hub.subscribe_events(tid).unwrap();
        let client = adapter.ensure_client().await.unwrap();
        let counts = client.call("test/emit_live", json!({})).await.unwrap();
        assert_eq!(counts.get("resumeCalls").and_then(Value::as_i64), Some(1));
        assert_eq!(counts.get("turnsCalls").and_then(Value::as_i64), Some(1));

        let mut received = Vec::new();
        for _ in 0..4 {
            let ev = tokio::time::timeout(Duration::from_secs(2), live_sub.recv())
                .await
                .expect("expected live event")
                .expect("stream open");
            received.push(ev);
        }
        assert!(matches!(
            &received[0],
            TerminalActivityEvent::StepFinished { turn_id, item_id, exit_code: Some(0), .. }
            if turn_id == "turn-3" && item_id == "cmd-3"
        ));
        assert!(matches!(
            &received[1],
            TerminalActivityEvent::AssistantDelta { turn_id, item_id, delta, .. }
            if turn_id == "turn-3" && item_id == "a3" && delta == "all green"
        ));
        assert!(matches!(
            &received[2],
            TerminalActivityEvent::AssistantCompleted { turn_id, item_id, text: None, .. }
            if turn_id == "turn-3" && item_id == "a3"
        ));
        assert!(matches!(
            &received[3],
            TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Completed,
                duration_ms: Some(100),
                ..
            } if turn_id == "turn-3"
        ));

        // Unmaterialized and missing/unloaded threads return empty backfill cleanly without error.
        let unmat_turns = adapter
            .read_stream_backfill("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3ab", 3)
            .await
            .unwrap();
        assert!(unmat_turns.is_empty());
        let missing_turns = adapter
            .read_stream_backfill("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3ac", 3)
            .await
            .unwrap();
        assert!(missing_turns.is_empty());

        adapter.shutdown().await;
    }

    #[tokio::test]
    async fn model_list_uses_60s_cache_and_clears_on_shutdown() {
        let dir = tempdir().unwrap();
        let counter_path = dir.path().join("model_list_calls.txt");
        let script = write_stub_script(
            dir.path(),
            "stub_codex_model_cache.py",
            &format!(
                r#"import json, sys
from pathlib import Path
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
    if rid is None:
        continue
    if m == "initialize":
        send({{"jsonrpc":"2.0","id":rid,"result":{{"serverInfo":{{"name":"stub"}}}}}})
    elif m == "model/list":
        with COUNTER.open("a", encoding="utf-8") as f:
            f.write("1\n")
        send({{"jsonrpc":"2.0","id":rid,"result":{{"data":[{{"id":"gpt-5.4","displayName":"GPT 5.4"}}],"nextCursor":None}}}})
    else:
        send({{"jsonrpc":"2.0","id":rid,"result":{{}}}})
"#,
                counter = counter_path.to_string_lossy()
            ),
        );

        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            ..Default::default()
        });

        let (m1, m2) = tokio::join!(
            adapter.list_models_for_provider(Some("openai")),
            adapter.list_models_for_provider(Some("openai")),
        );
        assert_eq!(m1.unwrap().len(), 1);
        assert_eq!(m2.unwrap().len(), 1);
        assert_eq!(
            adapter
                .list_models_for_provider(Some("openai"))
                .await
                .unwrap()
                .len(),
            1
        );
        let calls_before = fs::read_to_string(&counter_path)
            .unwrap_or_default()
            .lines()
            .count();
        assert_eq!(calls_before, 1, "expected 60s model/list cache hit");

        // Shutdown clears cached models; subsequent query refreshes from daemon.
        adapter.shutdown().await;
        assert_eq!(
            adapter
                .list_models_for_provider(Some("openai"))
                .await
                .unwrap()
                .len(),
            1
        );
        let calls_after = fs::read_to_string(&counter_path)
            .unwrap_or_default()
            .lines()
            .count();
        assert_eq!(calls_after, 2, "expected cache clear on shutdown");

        adapter.shutdown().await;
    }

    #[tokio::test]
    async fn resume_thread_structured_with_effort_aligns_and_degrades_on_rejection() {
        let dir = tempdir().unwrap();
        let script = write_stub_script(
            dir.path(),
            "stub_codex_resume_effort.py",
            r#"import json, sys

tid_ok = "0194f1c1-1111-7000-8000-000000000051"
tid_reject = "0194f1c1-1111-7000-8000-000000000052"
efforts = {tid_ok: "low", tid_reject: "medium"}

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    req_id = msg.get("id")
    method = msg.get("method")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "model/list":
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "data": [{
                    "id": "gpt-5.4",
                    "model": "gpt-5.4",
                    "displayName": "GPT-5.4",
                    "defaultReasoningEffort": "medium",
                    "supportedReasoningEfforts": [
                        {"reasoningEffort": "low"},
                        {"reasoningEffort": "medium"},
                        {"reasoningEffort": "high"},
                        {"reasoningEffort": "xhigh"}
                    ]
                }],
                "nextCursor": None
            }
        }) + "\n")
    elif method == "thread/read":
        tid = params.get("threadId")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "reasoningEffort": efforts.get(tid, "low"),
                "thread": {
                    "id": tid,
                    "modelProvider": "openai",
                    "model": "gpt-5.4",
                    "name": "Codex Worker",
                    "status": {"type": "notLoaded"},
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    elif method == "thread/list":
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {"data": [], "nextCursor": None}}) + "\n")
    elif method == "thread/resume":
        tid = params.get("threadId")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "reasoningEffort": efforts.get(tid, "low"),
                "thread": {
                    "id": tid,
                    "modelProvider": "openai",
                    "model": "gpt-5.4",
                    "name": "Codex Worker",
                    "status": {"type": "idle"},
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    elif method == "thread/settings/update":
        tid = params.get("threadId")
        eff = params.get("effort")
        if tid == tid_reject:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32602, "message": "effort rejected"}
            }) + "\n")
        else:
            efforts[tid] = eff
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"reasoningEffort": eff}
            }) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {}}) + "\n")
    sys.stdout.flush()
"#,
        );

        let adapter = CodexAdapter::new(CodexConfig {
            command: vec!["python3".into(), script],
            timeout: Duration::from_secs(3),
            ..Default::default()
        })
        .with_effort_resolver(Arc::new(|_| Some("high".into())));

        // 1. Aligns stored effort ("xhigh") over resumed ("low") and configured ("high").
        let aligned = adapter
            .resume_thread_structured_with_effort(
                "0194f1c1-1111-7000-8000-000000000051",
                "/tmp/ws",
                Some("xhigh"),
            )
            .await
            .unwrap();
        assert_eq!(aligned.reasoning_effort.as_deref(), Some("xhigh"));

        // 2. When thread/settings/update is rejected, resume still succeeds with resumed effort ("medium").
        let degraded = adapter
            .resume_thread_structured_with_effort(
                "0194f1c1-1111-7000-8000-000000000052",
                "/tmp/ws",
                Some("xhigh"),
            )
            .await
            .unwrap();
        assert_eq!(degraded.reasoning_effort.as_deref(), Some("medium"));

        adapter.shutdown().await;
    }
}
