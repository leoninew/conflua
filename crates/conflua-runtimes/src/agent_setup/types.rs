use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use chrono::{DateTime, Utc};
use conflua_domain::models::AgentRuntime;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const ALL_AGENT_RUNTIMES: [AgentRuntime; 4] = [
    AgentRuntime::Codex,
    AgentRuntime::Antigravity,
    AgentRuntime::Grok,
    AgentRuntime::Claude,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentSetupPlatform {
    Windows,
    Macos,
    Linux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentInstallStatus {
    Installed,
    Missing,
    InvalidPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentInstallJobStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentInstallShell {
    Powershell,
    Sh,
    Bash,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPrerequisite {
    pub id: String,
    pub satisfied: bool,
    pub required: bool,
    pub docs_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRecommendedInstall {
    pub id: String,
    pub shell: AgentInstallShell,
    pub command: String,
    pub source_domain: String,
    pub target_dir: String,
    pub requires_node: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAlternativeInstall {
    pub id: String,
    pub command: String,
    pub requires_node: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInstallGuide {
    pub docs_url: String,
    pub recommended: AgentRecommendedInstall,
    #[serde(default)]
    pub alternatives: Vec<AgentAlternativeInstall>,
    pub login_command: String,
    pub verify_command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInstallJob {
    pub job_id: String,
    pub runtime: AgentRuntime,
    pub status: AgentInstallJobStatus,
    pub using_proxy: bool,
    pub started_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    pub log_cursor: usize,
    #[serde(default)]
    pub logs: Vec<String>,
    pub logs_truncated: bool,
    pub plugin_sync_triggered: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSetupItem {
    pub runtime: AgentRuntime,
    pub status: AgentInstallStatus,
    pub configured_path: String,
    pub resolved_path: Option<String>,
    pub detected_default_path: Option<String>,
    pub version: Option<String>,
    pub https_proxy: String,
    #[serde(default)]
    pub prerequisites: Vec<AgentPrerequisite>,
    pub guide: AgentInstallGuide,
    pub install_job: Option<AgentInstallJob>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsSetupSnapshot {
    pub platform: AgentSetupPlatform,
    pub can_install: bool,
    pub can_open_login_terminal: bool,
    pub agents: BTreeMap<String, AgentSetupItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSetupDetailResponse {
    pub platform: AgentSetupPlatform,
    pub can_install: bool,
    pub can_open_login_terminal: bool,
    pub agent: AgentSetupItem,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInstallJobResponse {
    pub job: Option<AgentInstallJob>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInstallStatusResponse {
    pub job: Option<AgentInstallJob>,
    pub agent: Option<AgentSetupItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenLoginTerminalResponse {
    pub launched: bool,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeSnapshot {
    pub runtime: AgentRuntime,
    pub status: AgentInstallStatus,
    pub configured_path: String,
    pub resolved_path: Option<String>,
    pub detected_default_path: Option<String>,
    pub version: Option<String>,
    pub prerequisites: Vec<AgentPrerequisite>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallExecutionResult {
    pub exit_code: Option<i32>,
    pub cancelled: bool,
    pub timed_out: bool,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentPrefEntry {
    pub path: String,
    pub https_proxy: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AgentSetupError {
    #[error("Agent installation is already running for {}", .0.as_str())]
    Conflict(AgentRuntime),
    #[error("No installation job found for {}", .0.as_str())]
    NotFound(AgentRuntime),
    #[error("Agent {} is not installed", .0.as_str())]
    NotInstalled(AgentRuntime),
    #[error("{0}")]
    InstallerUnavailable(String),
    #[error("{0}")]
    LoginTerminalUnavailable(String),
    #[error("{0}")]
    Failed(String),
}

impl AgentSetupError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Conflict(_) => "agent_install_conflict",
            Self::NotFound(_) => "agent_install_not_found",
            Self::NotInstalled(_) => "agent_not_installed",
            Self::InstallerUnavailable(_) => "installer_unavailable",
            Self::LoginTerminalUnavailable(_) => "login_terminal_unavailable",
            Self::Failed(_) => "install_failed",
        }
    }

    pub fn http_status(&self) -> u16 {
        match self {
            Self::Conflict(_) | Self::NotInstalled(_) => 409,
            Self::NotFound(_) => 404,
            Self::InstallerUnavailable(_) | Self::LoginTerminalUnavailable(_) => 503,
            Self::Failed(_) => 500,
        }
    }
}

type CancelHook = Arc<dyn Fn() + Send + Sync>;
type CancelHookList = Vec<(u64, CancelHook)>;

/// Thread-safe cooperative cancellation flag with optional cancel callbacks.
#[derive(Clone, Default)]
pub struct InstallCancellation {
    cancelled: Arc<AtomicBool>,
    hooks: Arc<Mutex<CancelHookList>>,
    next_id: Arc<Mutex<u64>>,
}

impl InstallCancellation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let callbacks: Vec<Arc<dyn Fn() + Send + Sync>> = self
            .hooks
            .lock()
            .map(|list| list.iter().map(|(_, cb)| Arc::clone(cb)).collect())
            .unwrap_or_default();
        for cb in callbacks {
            cb();
        }
    }

    pub fn register<F>(&self, callback: F) -> u64
    where
        F: Fn() + Send + Sync + 'static,
    {
        if self.is_cancelled() {
            callback();
            return 0;
        }
        let mut id_guard = self.next_id.lock().unwrap_or_else(|e| e.into_inner());
        *id_guard += 1;
        let id = *id_guard;
        drop(id_guard);
        let mut hooks = self.hooks.lock().unwrap_or_else(|e| e.into_inner());
        hooks.push((id, Arc::new(callback)));
        id
    }

    pub fn unregister(&self, id: u64) {
        if id == 0 {
            return;
        }
        if let Ok(mut hooks) = self.hooks.lock() {
            hooks.retain(|(entry_id, _)| *entry_id != id);
        }
    }
}

pub fn runtime_key(runtime: AgentRuntime) -> &'static str {
    runtime.as_str()
}

/// Generate a collision-resistant RFC 4122 v4-formatted UUID without requiring `uuid/v4`.
pub(crate) fn new_uuid_v4() -> uuid::Uuid {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::AtomicU64;

    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u64(seq);
    h1.write_i64(Utc::now().timestamp_nanos_opt().unwrap_or(0));
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    h2.write_u32(std::process::id());
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&h1.finish().to_le_bytes());
    bytes[8..].copy_from_slice(&h2.finish().to_le_bytes());
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    uuid::Uuid::from_bytes(bytes)
}
