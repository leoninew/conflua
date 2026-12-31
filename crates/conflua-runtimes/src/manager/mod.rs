mod capabilities;
mod config;
mod lifecycle;
mod skills;
#[cfg(test)]
mod tests;

use skills::runtime_home_dir;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use conflua_domain::models::AgentRuntime;
use conflua_domain::preferences::StoredPreferences;

use crate::acp::adapter::AcpRuntimeAdapter;
use crate::acp::antigravity::AntigravityDialect;
use crate::acp::grok::GrokDialect;
use crate::acp::AcpEventNormalizer;
use crate::agent_setup::{AgentPrefEntry, AgentSetupPreferencesProvider, AgentSetupService};
use crate::claude::ClaudeRuntimeAdapter;
use crate::codex::adapter::CodexResumeError;
use crate::codex::{CodexAdapter, CodexTerminalBridge};
use crate::plugin_sync::{resolve_bundled_plugin_dir, sync_plugin_dir};
use crate::terminal::TerminalHub;
use crate::traits::{RuntimeKind, SessionActivityCallback, SkillOption};

pub(super) const SKILL_DISCOVERY_CACHE_TTL: Duration = Duration::from_secs(8);
pub(super) const MAX_SKILL_DISCOVERY_CACHE_ENTRIES: usize = 256;

pub(super) type SkillsCacheKey = (String, Vec<RuntimeKind>);

pub fn runtime_to_domain(kind: RuntimeKind) -> AgentRuntime {
    match kind {
        RuntimeKind::Codex => AgentRuntime::Codex,
        RuntimeKind::Antigravity => AgentRuntime::Antigravity,
        RuntimeKind::Grok => AgentRuntime::Grok,
        RuntimeKind::Claude => AgentRuntime::Claude,
    }
}

pub fn domain_to_runtime(rt: AgentRuntime) -> RuntimeKind {
    match rt {
        AgentRuntime::Codex => RuntimeKind::Codex,
        AgentRuntime::Antigravity => RuntimeKind::Antigravity,
        AgentRuntime::Grok => RuntimeKind::Grok,
        AgentRuntime::Claude => RuntimeKind::Claude,
    }
}

/// Callback providing the latest persisted `preferences.json` snapshot.
pub type PreferencesSnapshotFn = Arc<dyn Fn() -> StoredPreferences + Send + Sync>;

pub(super) struct ClosureSetupPrefs(PreferencesSnapshotFn);

impl AgentSetupPreferencesProvider for ClosureSetupPrefs {
    fn get_agent_prefs(&self, runtime: AgentRuntime) -> AgentPrefEntry {
        let prefs = (self.0)();
        let agents = prefs.agents.unwrap_or_default();
        let (entry, default_cmd) = match runtime {
            AgentRuntime::Codex => (agents.codex, "codex"),
            AgentRuntime::Antigravity => (agents.antigravity, "agy"),
            AgentRuntime::Grok => (agents.grok, "grok"),
            AgentRuntime::Claude => (agents.claude, "claude"),
        };
        let path = entry
            .as_ref()
            .and_then(|e| e.path.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_cmd)
            .to_string();
        let https_proxy = entry
            .as_ref()
            .and_then(|e| e.https_proxy.as_deref())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        AgentPrefEntry { path, https_proxy }
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeManagerConfig {
    pub conflua_url: String,
    pub cli_executable: String,
    pub user_root: PathBuf,
    pub default_timeout: Duration,
    pub session_name_max_length: usize,
    pub model_cache_ttl: Duration,
}

/// Resolve the `conflua-cli` executable path injected into managed agent MCP server configs.
///
/// Precedence:
/// 1. If `current_exe` itself has file stem `conflua-cli` (case-insensitive), keep it as-is.
/// 2. Probe sibling `<exe_dir>/conflua-cli[.exe]` (Windows packaged install & Cargo dev builds).
/// 3. Probe macOS single-process `.app` layout `<exe_dir>/../Resources/backend/conflua-cli`.
/// 4. Fall back to `"conflua"` (resolved via `$PATH`); never return a GUI shell binary or
///    `conflua-server`, neither of which implements the `mcp` subcommand.
pub fn resolve_cli_executable(current_exe: Option<&Path>) -> String {
    if let Some(exe) = current_exe {
        if exe
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|stem| stem.eq_ignore_ascii_case("conflua-cli"))
        {
            return exe.display().to_string();
        }
        if let Some(exe_dir) = exe.parent() {
            let names: &[&str] = if cfg!(windows) {
                &["conflua-cli.exe", "conflua-cli"]
            } else {
                &["conflua-cli", "conflua-cli.exe"]
            };
            let mut dirs = vec![exe_dir.to_path_buf()];
            if let Some(contents_dir) = exe_dir.parent() {
                dirs.push(contents_dir.join("Resources").join("backend"));
            }
            for dir in dirs {
                for name in names {
                    let candidate = dir.join(name);
                    if candidate.is_file() {
                        return candidate.display().to_string();
                    }
                }
            }
        }
    }
    "conflua".to_string()
}

impl RuntimeManagerConfig {
    pub fn new(conflua_url: impl Into<String>, user_root: PathBuf) -> Self {
        let current_exe = std::env::current_exe().ok();
        Self::new_with_exe(conflua_url, user_root, current_exe.as_deref())
    }

    pub fn new_with_exe(
        conflua_url: impl Into<String>,
        user_root: PathBuf,
        current_exe: Option<&Path>,
    ) -> Self {
        Self {
            conflua_url: conflua_url.into(),
            cli_executable: resolve_cli_executable(current_exe),
            user_root,
            default_timeout: Duration::from_secs(30),
            session_name_max_length: 40,
            model_cache_ttl: Duration::from_secs(60),
        }
    }
}

pub(super) struct CachedAdapters {
    codex_key: (String, String, String),
    codex: Arc<CodexAdapter>,
    agy_key: (String, String, String),
    agy: Arc<AcpRuntimeAdapter<AntigravityDialect>>,
    grok_key: (String, String, String),
    grok: Arc<AcpRuntimeAdapter<GrokDialect>>,
    claude_key: (String, String, String),
    claude: Arc<ClaudeRuntimeAdapter>,
}

/// Aggregated manager uniting Codex, Antigravity, Grok, Claude, `TerminalHub`, and `AgentSetupService`.
pub struct RuntimeManager {
    config: RuntimeManagerConfig,
    prefs_fn: PreferencesSnapshotFn,
    terminal_hub: TerminalHub,
    codex_terminal_bridge: Arc<CodexTerminalBridge>,
    acp_normalizer: Arc<AcpEventNormalizer>,
    agent_setup: AgentSetupService,
    adapters: Mutex<Option<CachedAdapters>>,
    session_runtimes: Mutex<HashMap<String, RuntimeKind>>,
    skills_cache: Mutex<HashMap<SkillsCacheKey, (Instant, Vec<SkillOption>)>>,
    activity_cb: Arc<RwLock<Option<SessionActivityCallback>>>,
}

/// Structured session resume failure aligned with Python `MemberResumeConflictError` /
/// `MemberResumeUnavailableError` and frontend `useMemberResume.ts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionResumeError {
    pub code: &'static str,
    pub message: String,
    pub is_conflict: bool,
    pub outcome: Option<&'static str>,
    pub phase: &'static str,
    pub session_id: String,
    pub recovery: Option<&'static str>,
    pub unarchived: bool,
    pub runtime: &'static str,
}

impl From<CodexResumeError> for SessionResumeError {
    fn from(err: CodexResumeError) -> Self {
        Self {
            code: err.code,
            message: err.message,
            is_conflict: err.is_conflict,
            outcome: err.outcome,
            phase: err.phase,
            session_id: err.session_id,
            recovery: err.recovery,
            unarchived: err.unarchived,
            runtime: "codex",
        }
    }
}

pub(super) fn sync_bundled_plugin_for_runtime(runtime: AgentRuntime) -> bool {
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    let Some(plugin_dir) = resolve_bundled_plugin_dir(exe.as_deref(), cwd.as_deref()) else {
        return false;
    };
    let Some(home) = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
    else {
        return false;
    };
    let kind = domain_to_runtime(runtime);
    let rt_home = runtime_home_dir(&home, kind, true);
    let dest = match kind {
        RuntimeKind::Antigravity => rt_home.join("plugins").join("conflua"),
        RuntimeKind::Codex => rt_home
            .join("plugins")
            .join("cache")
            .join("conflua-local")
            .join("conflua")
            .join("local"),
        RuntimeKind::Claude => rt_home.join("plugins").join("conflua"),
        RuntimeKind::Grok => rt_home.join("installed-plugins").join("conflua"),
    };
    match sync_plugin_dir(&plugin_dir, &dest) {
        Ok(_) => true,
        Err(err) => {
            tracing::warn!(
                runtime = kind.as_str(),
                dest = %dest.display(),
                error = %err,
                "post-install bundled plugin sync failed"
            );
            false
        }
    }
}
