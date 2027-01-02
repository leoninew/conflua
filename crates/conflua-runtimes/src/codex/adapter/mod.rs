mod queue_skills;
mod resume;
mod session;
#[cfg(test)]
mod tests;
mod trait_impl;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Mutex;

use crate::codex::parsing::{apply_thread_envelope, canonical_session_id_key, preview_title};
use crate::codex::rpc::{CodexCloseHandler, CodexNotificationHandler, CodexStdioClient};
use crate::traits::{ModelInfo, PromptMode, RuntimeKind, SessionInfo, SessionStatus};

pub(super) const CODEX_MODEL_CACHE_TTL: Duration = Duration::from_secs(60);
pub(super) const CODEX_LIST_SESSIONS_READ_CONCURRENCY: usize = 8;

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

pub(super) type ModelCacheMap = HashMap<Option<String>, (Instant, Vec<ModelInfo>)>;

/// Codex app-server JSON-RPC 2.0 runtime adapter.
pub struct CodexAdapter {
    config: CodexConfig,
    client: Mutex<Option<Arc<CodexStdioClient>>>,
    known_sessions: std::sync::Mutex<HashMap<String, SessionInfo>>,
    subscribed_threads: std::sync::Mutex<HashSet<String>>,
    session_prompt_modes: std::sync::Mutex<HashMap<String, PromptMode>>,
    direct_prompt_announced: std::sync::Mutex<HashSet<String>>,
    model_cache: std::sync::Mutex<ModelCacheMap>,
    model_refresh_lock: Mutex<()>,
    on_notification: Option<CodexNotificationHandler>,
    on_close: Option<CodexCloseHandler>,
    effort_resolver: Option<crate::traits::ModelEffortResolver>,
}

impl CodexAdapter {
    pub fn new(config: CodexConfig) -> Self {
        Self {
            config,
            client: Mutex::new(None),
            known_sessions: std::sync::Mutex::new(HashMap::new()),
            subscribed_threads: std::sync::Mutex::new(HashSet::new()),
            session_prompt_modes: std::sync::Mutex::new(HashMap::new()),
            direct_prompt_announced: std::sync::Mutex::new(HashSet::new()),
            model_cache: std::sync::Mutex::new(HashMap::new()),
            model_refresh_lock: Mutex::new(()),
            on_notification: None,
            on_close: None,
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

    pub fn with_close_handler(mut self, handler: CodexCloseHandler) -> Self {
        self.on_close = Some(handler);
        self
    }

    pub(super) async fn live_client(&self) -> Option<Arc<CodexStdioClient>> {
        let guard = self.client.lock().await;
        guard.as_ref().filter(|c| !c.is_closed()).cloned()
    }

    pub(super) fn mark_subscribed(&self, thread_id: &str) {
        if let Ok(mut set) = self.subscribed_threads.lock() {
            set.insert(canonical_session_id_key(thread_id));
        }
    }

    pub(super) fn clear_subscribed(&self, thread_id: &str) {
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

    pub(super) fn is_subscribed(&self, thread_id: &str) -> bool {
        self.subscribed_threads
            .lock()
            .ok()
            .is_some_and(|set| set.contains(&canonical_session_id_key(thread_id)))
    }

    pub(super) fn remember_session(&self, info: &SessionInfo) {
        if let Ok(mut map) = self.known_sessions.lock() {
            map.insert(canonical_session_id_key(&info.id), info.clone());
        }
    }

    pub(super) fn get_remembered_session(&self, thread_id: &str) -> Option<SessionInfo> {
        self.known_sessions
            .lock()
            .ok()
            .and_then(|map| map.get(&canonical_session_id_key(thread_id)).cloned())
    }

    pub(super) fn forget_session(&self, thread_id: &str) {
        if let Ok(mut map) = self.known_sessions.lock() {
            map.remove(&canonical_session_id_key(thread_id));
        }
        self.clear_subscribed(thread_id);
    }

    pub fn remember_session_prompt_mode(&self, thread_id: &str, mode: PromptMode) {
        let key = canonical_session_id_key(thread_id);
        if let Ok(mut map) = self.session_prompt_modes.lock() {
            map.insert(key.clone(), mode);
        }
        if !mode.is_direct() {
            if let Ok(mut set) = self.direct_prompt_announced.lock() {
                set.remove(&key);
            }
        }
    }

    pub fn prompt_mode_for_session(&self, thread_id: &str) -> PromptMode {
        let key = canonical_session_id_key(thread_id);
        self.session_prompt_modes
            .lock()
            .ok()
            .and_then(|map| map.get(&key).copied())
            .unwrap_or_default()
    }

    pub(super) fn is_direct_prompt_announced(&self, thread_id: &str) -> bool {
        let key = canonical_session_id_key(thread_id);
        self.direct_prompt_announced
            .lock()
            .ok()
            .is_some_and(|set| set.contains(&key))
    }

    pub(super) fn mark_direct_prompt_announced(&self, thread_id: &str) {
        let key = canonical_session_id_key(thread_id);
        if let Ok(mut set) = self.direct_prompt_announced.lock() {
            set.insert(key);
        }
    }

    pub(super) fn clear_direct_prompt_announced(&self, thread_id: &str) {
        let key = canonical_session_id_key(thread_id);
        if let Ok(mut set) = self.direct_prompt_announced.lock() {
            set.remove(&key);
        }
    }

    pub(super) fn clear_remembered_sessions(&self) {
        if let Ok(mut map) = self.known_sessions.lock() {
            map.clear();
        }
        if let Ok(mut set) = self.subscribed_threads.lock() {
            set.clear();
        }
        if let Ok(mut set) = self.direct_prompt_announced.lock() {
            set.clear();
        }
        if let Ok(mut cache) = self.model_cache.lock() {
            cache.clear();
        }
    }

    pub(super) fn fallback_loaded_session(&self, thread_id: &str) -> SessionInfo {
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

    pub(super) fn synthesize_started_session(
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
}
