mod session;
#[cfg(test)]
mod tests;
mod worker;

use worker::ManagedAcpSession;

use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Mutex;

use crate::acp::dialect::AcpDialect;
use crate::acp::rpc::AcpNotificationHandler;
use crate::terminal::TerminalHub;
use crate::traits::{
    ModelInfo, PromptMode, RuntimeKind, SessionActivityCallback, SessionInfo, SessionStatus,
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

pub(super) const ACP_SESSION_LIST_CACHE_TTL: Duration = Duration::from_secs(4);
pub(super) const MAX_ACP_SESSION_LIST_CACHE_ENTRIES: usize = 64;

pub(super) struct CachedModels {
    fetched_at: Instant,
    models: Vec<ModelInfo>,
}

pub(super) struct CachedSessionList {
    fetched_at: Instant,
    sessions: Vec<SessionInfo>,
}

#[derive(Default)]
pub(super) struct PromptTracker {
    sending: usize,
    active: HashSet<u64>,
}

impl PromptTracker {
    pub(super) fn is_busy(&self) -> bool {
        self.sending > 0 || !self.active.is_empty()
    }
}

pub(super) fn activity_label(runtime: RuntimeKind, status: SessionStatus) -> String {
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
pub(super) struct AcpCommandOption {
    name: String,
    description: String,
}

pub(super) fn parse_available_commands(raw: Option<&Value>) -> Vec<AcpCommandOption> {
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

pub(super) fn invoke_activity(slot: &RwLock<Option<SessionActivityCallback>>, session_id: &str) {
    let cb = slot.read().ok().and_then(|g| g.clone());
    if let Some(callback) = cb {
        callback(session_id);
    }
}

pub(super) fn has_terminal_event_handler(slot: &RwLock<Option<AcpTerminalEventHandler>>) -> bool {
    slot.read().ok().is_some_and(|g| g.is_some())
}

pub(super) fn invoke_terminal_event(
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

/// Shared ACP JSON-RPC 2.0 adapter parameterized by `AcpDialect` (`AntigravityDialect` / `GrokDialect`).
///
/// Each hosted session runs inside an isolated `ManagedAcpSession` subprocess; `list_sessions`
/// uses a short-lived metadata RPC process closed immediately after the call returns.
pub struct AcpRuntimeAdapter<D: AcpDialect> {
    dialect: D,
    config: AcpLaunchConfig,
    workers: StdMutex<HashMap<String, Arc<ManagedAcpSession>>>,
    session_prompt_modes: StdMutex<HashMap<String, PromptMode>>,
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
