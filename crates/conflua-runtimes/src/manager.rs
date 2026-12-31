use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

const SKILL_DISCOVERY_CACHE_TTL: Duration = Duration::from_secs(8);
const MAX_SKILL_DISCOVERY_CACHE_ENTRIES: usize = 256;

type SkillsCacheKey = (String, Vec<RuntimeKind>);

use conflua_domain::models::AgentRuntime;
use conflua_domain::preferences::StoredPreferences;
use serde_json::{json, Value};

use crate::acp::adapter::{AcpLaunchConfig, AcpRuntimeAdapter};
use crate::acp::antigravity::AntigravityDialect;
use crate::acp::grok::GrokDialect;
use crate::acp::AcpEventNormalizer;
use crate::agent_setup::{
    AgentPrefEntry, AgentSetupPreferencesProvider, AgentSetupService,
    LocalAgentEnvironmentInspector, LocalAgentInstaller,
};
use crate::claude::{ClaudeError, ClaudeRuntimeAdapter, ClaudeRuntimeConfig};
use crate::codex::adapter::CodexResumeError;
use crate::codex::{
    CodexAdapter, CodexConfig, CodexInputPage, CodexQueueHead, CodexQueuePage, CodexTerminalBridge,
};
use crate::inline_skills::make_local_skill_id;
use crate::plugin_sync::{
    deduplicate_skills, discover_skills_in_dir, is_newer, resolve_bundled_plugin_dir,
    sync_plugin_dir, workspace_skills_dir, DiscoveredSkill,
};
use crate::terminal::TerminalHub;
use crate::traits::{
    apply_allowed_models_to_catalog, filter_allowed_models, AgentRuntimeAdapter, CatalogIssue,
    DeliveryReceipt, DeliveryRequest, InterruptResult, McpServerOption, McpToolOption, ModelInfo,
    RuntimeError, RuntimeKind, RuntimeResult, SessionActivityCallback, SessionInfo,
    SessionModelCatalog, SessionModelOption, SessionStatus, SkillOption,
};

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

struct ClosureSetupPrefs(PreferencesSnapshotFn);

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

struct CachedAdapters {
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

fn sync_bundled_plugin_for_runtime(runtime: AgentRuntime) -> bool {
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

impl RuntimeManager {
    pub fn new(config: RuntimeManagerConfig, prefs_fn: PreferencesSnapshotFn) -> Self {
        crate::shell_env::prewarm_hydrated_env();
        let setup_prefs = Arc::new(ClosureSetupPrefs(Arc::clone(&prefs_fn)));
        let inspector = Arc::new(LocalAgentEnvironmentInspector::default());
        let installer = Arc::new(LocalAgentInstaller::default());
        let agent_setup = AgentSetupService::new(setup_prefs, inspector, installer)
            .with_on_install_succeeded(Arc::new(sync_bundled_plugin_for_runtime));
        let terminal_hub = TerminalHub::default();
        let codex_terminal_bridge =
            Arc::new(CodexTerminalBridge::new(Arc::new(terminal_hub.clone())));
        let acp_normalizer = Arc::new(AcpEventNormalizer::new(terminal_hub.clone()));
        Self {
            config,
            prefs_fn,
            terminal_hub,
            codex_terminal_bridge,
            acp_normalizer,
            agent_setup,
            adapters: Mutex::new(None),
            session_runtimes: Mutex::new(HashMap::new()),
            skills_cache: Mutex::new(HashMap::new()),
            activity_cb: Arc::new(RwLock::new(None)),
        }
    }

    pub fn set_activity_callback(&self, callback: SessionActivityCallback) {
        if let Ok(mut guard) = self.activity_cb.write() {
            *guard = Some(callback);
        }
        let fwd = self.forwarding_activity_callback();
        if let Ok(guard) = self.adapters.lock() {
            if let Some(ref cached) = *guard {
                cached.agy.set_activity_callback(Some(Arc::clone(&fwd)));
                cached.grok.set_activity_callback(Some(Arc::clone(&fwd)));
                cached.claude.set_activity_callback(Some(fwd));
            }
        }
    }

    fn forwarding_activity_callback(&self) -> SessionActivityCallback {
        let slot = Arc::clone(&self.activity_cb);
        Arc::new(move |session_id: &str| {
            let cb = slot.read().ok().and_then(|g| g.clone());
            if let Some(callback) = cb {
                callback(session_id);
            }
        })
    }

    fn notify_activity(&self, session_id: &str) {
        let cb = self.activity_cb.read().ok().and_then(|g| g.clone());
        if let Some(callback) = cb {
            callback(session_id);
        }
    }

    pub fn terminal_hub(&self) -> &TerminalHub {
        &self.terminal_hub
    }

    pub fn agent_setup(&self) -> &AgentSetupService {
        &self.agent_setup
    }

    pub fn conflua_url(&self) -> &str {
        &self.config.conflua_url
    }

    pub fn invalidate_setup_cache(&self) {
        self.agent_setup.invalidate_cache(None);
    }

    fn resolve_agent_settings_from_prefs(
        prefs: &StoredPreferences,
        kind: RuntimeKind,
    ) -> (String, String, String) {
        let agents = prefs.agents.as_ref();
        let (entry, default_cmd) = match kind {
            RuntimeKind::Codex => (agents.and_then(|a| a.codex.as_ref()), "codex"),
            RuntimeKind::Antigravity => (agents.and_then(|a| a.antigravity.as_ref()), "agy"),
            RuntimeKind::Grok => (agents.and_then(|a| a.grok.as_ref()), "grok"),
            RuntimeKind::Claude => (agents.and_then(|a| a.claude.as_ref()), "claude"),
        };
        let path = entry
            .and_then(|e| e.path.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_cmd)
            .to_string();
        let permission = entry
            .and_then(|e| e.permission.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("full-access")
            .to_string();
        let proxy = entry
            .and_then(|e| e.https_proxy.as_deref())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        (path, permission, proxy)
    }

    fn resolve_agent_settings(&self, kind: RuntimeKind) -> (String, String, String) {
        let prefs = (self.prefs_fn)();
        Self::resolve_agent_settings_from_prefs(&prefs, kind)
    }

    fn codex_command(path: &str) -> Vec<String> {
        vec![
            path.to_string(),
            "app-server".into(),
            "--listen".into(),
            "stdio://".into(),
        ]
    }

    fn agy_command(path: &str) -> Vec<String> {
        vec![path.to_string(), "acp".into(), "--stdio".into()]
    }

    fn grok_command(path: &str) -> Vec<String> {
        vec![
            path.to_string(),
            "--no-auto-update".into(),
            "agent".into(),
            "--no-leader".into(),
            "stdio".into(),
        ]
    }

    pub fn allowed_models(&self, kind: RuntimeKind) -> Vec<String> {
        let prefs = (self.prefs_fn)();
        let agents = prefs.agents.unwrap_or_default();
        let entry = match kind {
            RuntimeKind::Codex => agents.codex,
            RuntimeKind::Antigravity => agents.antigravity,
            RuntimeKind::Grok => agents.grok,
            RuntimeKind::Claude => agents.claude,
        };
        entry.and_then(|e| e.models).unwrap_or_default()
    }

    fn effort_resolver_for(&self, kind: RuntimeKind) -> crate::traits::ModelEffortResolver {
        let prefs_fn = Arc::clone(&self.prefs_fn);
        Arc::new(move |model: Option<&str>| {
            let model = model.map(str::trim).filter(|s| !s.is_empty())?;
            let prefs = (prefs_fn)();
            conflua_domain::preferences::agent_prefs_for(&prefs, kind.as_str())
                .and_then(|a| a.model_reasoning_efforts.as_ref())
                .and_then(|m| m.get(model))
                .cloned()
        })
    }

    pub fn resolve_default_model_and_effort(
        &self,
        kind: RuntimeKind,
        model: Option<&str>,
        effort: Option<&str>,
        selectable: &[SessionModelOption],
    ) -> (Option<String>, Option<String>) {
        let prefs = (self.prefs_fn)();
        let agent = conflua_domain::preferences::agent_prefs_for(&prefs, kind.as_str());
        let resolved_model = match model.map(str::trim).filter(|s| !s.is_empty()) {
            Some(m) => Some(m.to_string()),
            None => {
                let ids: Vec<String> = selectable.iter().map(|o| o.model.clone()).collect();
                conflua_domain::preferences::resolve_effective_default_model(
                    &ids,
                    agent.and_then(|a| a.default_model.as_deref()),
                )
                .map(ToOwned::to_owned)
            }
        };
        let resolved_effort = match effort.map(str::trim).filter(|s| !s.is_empty()) {
            Some(e) => Some(e.to_string()),
            None => resolved_model.as_deref().and_then(|m| {
                let cfg = agent
                    .and_then(|a| a.model_reasoning_efforts.as_ref())
                    .and_then(|map| map.get(m))
                    .map(String::as_str);
                if let Some(opt) = selectable.iter().find(|o| o.model == m) {
                    if !opt.supported_reasoning_efforts.is_empty() {
                        conflua_domain::preferences::resolve_effective_reasoning_effort(
                            &opt.supported_reasoning_efforts,
                            opt.default_reasoning_effort.as_deref(),
                            cfg,
                        )
                    } else {
                        None
                    }
                } else {
                    cfg.map(ToOwned::to_owned)
                }
            }),
        };
        (resolved_model, resolved_effort)
    }

    fn decorate_model_options(
        &self,
        kind: RuntimeKind,
        options: &mut [SessionModelOption],
        selectable_ids: &[String],
    ) {
        let prefs = (self.prefs_fn)();
        let agent = conflua_domain::preferences::agent_prefs_for(&prefs, kind.as_str());
        let configured_default = agent.and_then(|a| a.default_model.as_deref());
        let effective_default = conflua_domain::preferences::resolve_effective_default_model(
            selectable_ids,
            configured_default,
        )
        .map(ToOwned::to_owned);
        let efforts_map = agent.and_then(|a| a.model_reasoning_efforts.as_ref());
        for opt in options.iter_mut() {
            opt.is_default = effective_default.as_deref() == Some(opt.model.as_str());
            opt.configured_reasoning_effort = efforts_map.and_then(|m| m.get(&opt.model)).cloned();
            opt.effective_reasoning_effort =
                conflua_domain::preferences::resolve_effective_reasoning_effort(
                    &opt.supported_reasoning_efforts,
                    opt.default_reasoning_effort.as_deref(),
                    opt.configured_reasoning_effort.as_deref(),
                );
        }
    }

    fn build_codex(&self, path: &str, perm: &str, proxy: &str) -> Arc<CodexAdapter> {
        Arc::new(
            CodexAdapter::new(CodexConfig {
                command: Self::codex_command(path),
                cli_executable: self.config.cli_executable.clone(),
                conflua_url: self.config.conflua_url.clone(),
                timeout: self.config.default_timeout,
                permission: perm.to_string(),
                https_proxy: proxy.to_string(),
                session_name_max_length: self.config.session_name_max_length,
            })
            .with_notification_handler(self.codex_terminal_bridge.notification_handler())
            .with_effort_resolver(self.effort_resolver_for(RuntimeKind::Codex)),
        )
    }

    fn build_agy(
        &self,
        path: &str,
        perm: &str,
        proxy: &str,
    ) -> Arc<AcpRuntimeAdapter<AntigravityDialect>> {
        Arc::new(
            AcpRuntimeAdapter::new(
                AntigravityDialect,
                AcpLaunchConfig {
                    command: Self::agy_command(path),
                    cli_executable: self.config.cli_executable.clone(),
                    conflua_url: self.config.conflua_url.clone(),
                    timeout: self.config.default_timeout,
                    permission: perm.to_string(),
                    https_proxy: proxy.to_string(),
                    model_cache_ttl: self.config.model_cache_ttl,
                },
            )
            .with_terminal_event_handler(self.acp_normalizer.as_handler())
            .with_activity_callback(self.forwarding_activity_callback())
            .with_effort_resolver(self.effort_resolver_for(RuntimeKind::Antigravity)),
        )
    }

    fn build_grok(
        &self,
        path: &str,
        perm: &str,
        proxy: &str,
    ) -> Arc<AcpRuntimeAdapter<GrokDialect>> {
        Arc::new(
            AcpRuntimeAdapter::new(
                GrokDialect,
                AcpLaunchConfig {
                    command: Self::grok_command(path),
                    cli_executable: self.config.cli_executable.clone(),
                    conflua_url: self.config.conflua_url.clone(),
                    timeout: self.config.default_timeout,
                    permission: perm.to_string(),
                    https_proxy: proxy.to_string(),
                    model_cache_ttl: self.config.model_cache_ttl,
                },
            )
            .with_terminal_event_handler(self.acp_normalizer.as_handler())
            .with_activity_callback(self.forwarding_activity_callback())
            .with_effort_resolver(self.effort_resolver_for(RuntimeKind::Grok)),
        )
    }

    fn build_claude(&self, path: &str, perm: &str, proxy: &str) -> Arc<ClaudeRuntimeAdapter> {
        let cfg = ClaudeRuntimeConfig {
            command: vec![path.to_string()],
            timeout: self.config.default_timeout,
            permission: perm.to_string(),
            https_proxy: proxy.to_string(),
            mcp_command: self.config.cli_executable.clone(),
            mcp_args: vec!["mcp".to_string()],
        };
        let adapter = Arc::new(
            ClaudeRuntimeAdapter::new(self.config.conflua_url.clone(), cfg, None)
                .with_effort_resolver(self.effort_resolver_for(RuntimeKind::Claude)),
        );
        let normalizer = Arc::new(crate::claude::ClaudeEventNormalizer::new(
            self.terminal_hub.clone(),
        ));
        adapter.set_terminal_event_callback(Some(Arc::new(move |sid, event, data| {
            normalizer.handle_event(sid, event, data);
        })));
        adapter.set_activity_callback(Some(self.forwarding_activity_callback()));
        adapter
    }

    fn snapshot_adapters(&self) -> CachedAdapters {
        let prefs = (self.prefs_fn)();
        let codex_key = Self::resolve_agent_settings_from_prefs(&prefs, RuntimeKind::Codex);
        let agy_key = Self::resolve_agent_settings_from_prefs(&prefs, RuntimeKind::Antigravity);
        let grok_key = Self::resolve_agent_settings_from_prefs(&prefs, RuntimeKind::Grok);
        let claude_key = Self::resolve_agent_settings_from_prefs(&prefs, RuntimeKind::Claude);

        let mut guard = self.adapters.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut cached) = *guard {
            if cached.codex_key != codex_key {
                cached.codex = self.build_codex(&codex_key.0, &codex_key.1, &codex_key.2);
                cached.codex_key = codex_key;
            }
            if cached.agy_key != agy_key {
                cached.agy = self.build_agy(&agy_key.0, &agy_key.1, &agy_key.2);
                cached.agy_key = agy_key;
            }
            if cached.grok_key != grok_key {
                cached.grok = self.build_grok(&grok_key.0, &grok_key.1, &grok_key.2);
                cached.grok_key = grok_key;
            }
            if cached.claude_key != claude_key {
                cached.claude = self.build_claude(&claude_key.0, &claude_key.1, &claude_key.2);
                cached.claude_key = claude_key;
            }
            return CachedAdapters {
                codex_key: cached.codex_key.clone(),
                codex: Arc::clone(&cached.codex),
                agy_key: cached.agy_key.clone(),
                agy: Arc::clone(&cached.agy),
                grok_key: cached.grok_key.clone(),
                grok: Arc::clone(&cached.grok),
                claude_key: cached.claude_key.clone(),
                claude: Arc::clone(&cached.claude),
            };
        }

        let created = CachedAdapters {
            codex: self.build_codex(&codex_key.0, &codex_key.1, &codex_key.2),
            codex_key,
            agy: self.build_agy(&agy_key.0, &agy_key.1, &agy_key.2),
            agy_key,
            grok: self.build_grok(&grok_key.0, &grok_key.1, &grok_key.2),
            grok_key,
            claude: self.build_claude(&claude_key.0, &claude_key.1, &claude_key.2),
            claude_key,
        };
        let cloned = CachedAdapters {
            codex_key: created.codex_key.clone(),
            codex: Arc::clone(&created.codex),
            agy_key: created.agy_key.clone(),
            agy: Arc::clone(&created.agy),
            grok_key: created.grok_key.clone(),
            grok: Arc::clone(&created.grok),
            claude_key: created.claude_key.clone(),
            claude: Arc::clone(&created.claude),
        };
        *guard = Some(created);
        cloned
    }

    pub fn remember_session_runtime(&self, session_id: &str, kind: RuntimeKind) {
        if let Ok(mut map) = self.session_runtimes.lock() {
            map.insert(session_id.to_string(), kind);
        }
    }

    fn same_session_id(left: &str, right: &str) -> bool {
        let l = left.trim();
        let r = right.trim();
        match (uuid::Uuid::parse_str(l), uuid::Uuid::parse_str(r)) {
            (Ok(a), Ok(b)) => a == b,
            _ => l.eq_ignore_ascii_case(r),
        }
    }

    fn is_codex_session_missing_error(err: &RuntimeError) -> bool {
        match err {
            RuntimeError::SessionUnavailable { .. } => true,
            RuntimeError::RpcRejected { code, message, .. } if *code != -32601 => {
                let lower = message.to_ascii_lowercase();
                lower.contains("not found")
                    || lower.contains("no rollout found")
                    || lower.contains("thread not loaded")
                    || lower.contains("unknown thread")
                    || lower.contains("does not exist")
            }
            _ => false,
        }
    }

    pub fn known_runtime_for_session(&self, session_id: &str) -> Option<RuntimeKind> {
        let map = self.session_runtimes.lock().ok()?;
        if let Some(kind) = map.get(session_id) {
            return Some(*kind);
        }
        map.iter()
            .find(|(k, _)| Self::same_session_id(k, session_id))
            .map(|(_, kind)| *kind)
    }

    pub fn runtime_for_session(&self, session_id: &str) -> RuntimeKind {
        self.known_runtime_for_session(session_id)
            .unwrap_or(RuntimeKind::Codex)
    }

    async fn find_session_in_runtime(
        &self,
        cached: &CachedAdapters,
        kind: RuntimeKind,
        session_id: &str,
    ) -> RuntimeResult<Option<SessionInfo>> {
        match kind {
            RuntimeKind::Codex => match cached.codex.read_thread(session_id).await {
                Ok(info) => Ok(Some(info)),
                Err(err) if Self::is_codex_session_missing_error(&err) => {
                    let sessions = cached.codex.list_sessions(None).await?;
                    Ok(sessions
                        .into_iter()
                        .find(|s| Self::same_session_id(&s.id, session_id)))
                }
                Err(err) => Err(err),
            },
            RuntimeKind::Antigravity => {
                if let Some(snap) = cached.agy.live_session_snapshot(session_id) {
                    return Ok(Some(snap));
                }
                let sessions = cached.agy.list_sessions(None).await?;
                Ok(sessions
                    .into_iter()
                    .find(|s| Self::same_session_id(&s.id, session_id)))
            }
            RuntimeKind::Grok => {
                if let Some(snap) = cached.grok.live_session_snapshot(session_id) {
                    return Ok(Some(snap));
                }
                let sessions = cached.grok.list_sessions(None).await?;
                Ok(sessions
                    .into_iter()
                    .find(|s| Self::same_session_id(&s.id, session_id)))
            }
            RuntimeKind::Claude => {
                Ok(cached
                    .claude
                    .find_session_async(session_id)
                    .await
                    .map(|c| SessionInfo {
                        id: c.id,
                        runtime: RuntimeKind::Claude,
                        provider: if c.provider.trim().is_empty() {
                            "claude".into()
                        } else {
                            c.provider
                        },
                        name: c.name,
                        status: match c.status.as_str() {
                            "active" | "busy" => SessionStatus::Active,
                            "idle" => SessionStatus::Idle,
                            "offline" => SessionStatus::Offline,
                            "error" => SessionStatus::Error,
                            _ => SessionStatus::Unavailable,
                        },
                        archived: false,
                        model: c.model,
                        reasoning_effort: c.reasoning_effort,
                        cwd: c.cwd,
                        updated_at: None,
                        extra: Value::Null,
                    }))
            }
        }
    }

    pub async fn find_session(
        &self,
        session_id: &str,
        runtime: Option<RuntimeKind>,
    ) -> RuntimeResult<Option<SessionInfo>> {
        let cached = self.snapshot_adapters();
        if let Some(kind) = runtime {
            let found = self
                .find_session_in_runtime(&cached, kind, session_id)
                .await?;
            if let Some(ref info) = found {
                self.remember_session_runtime(&info.id, kind);
            }
            return Ok(found);
        }

        let primary = self.runtime_for_session(session_id);
        let mut candidates = Vec::with_capacity(4);
        candidates.push(primary);
        for kind in [
            RuntimeKind::Codex,
            RuntimeKind::Antigravity,
            RuntimeKind::Grok,
            RuntimeKind::Claude,
        ] {
            if !candidates.contains(&kind) {
                candidates.push(kind);
            }
        }

        let mut last_error: Option<RuntimeError> = None;
        for kind in candidates {
            match self
                .find_session_in_runtime(&cached, kind, session_id)
                .await
            {
                Ok(Some(info)) => {
                    self.remember_session_runtime(&info.id, kind);
                    return Ok(Some(info));
                }
                Ok(None) => {}
                Err(err) => {
                    last_error = Some(err);
                }
            }
        }

        if let Some(err) = last_error {
            return Err(err);
        }
        Ok(None)
    }

    /// Return the subset of `session_ids` currently connected/live on their respective runtimes.
    pub async fn connected_sessions(
        &self,
        session_ids: &[String],
    ) -> RuntimeResult<HashSet<String>> {
        if session_ids.is_empty() {
            return Ok(HashSet::new());
        }
        let cached = self.snapshot_adapters();
        let mut by_rt: HashMap<RuntimeKind, Vec<String>> = HashMap::new();
        for sid in session_ids {
            by_rt
                .entry(self.runtime_for_session(sid))
                .or_default()
                .push(sid.clone());
        }
        let mut connected = HashSet::new();
        for (kind, ids) in by_rt {
            match kind {
                RuntimeKind::Codex => {
                    let found = cached.codex.connected_thread_ids(&ids).await?;
                    connected.extend(found);
                }
                RuntimeKind::Antigravity => {
                    let active = cached.agy.active_worker_session_ids();
                    for sid in ids {
                        if active.iter().any(|a| Self::same_session_id(a, &sid)) {
                            connected.insert(sid);
                        }
                    }
                }
                RuntimeKind::Grok => {
                    let active = cached.grok.active_worker_session_ids();
                    for sid in ids {
                        if active.iter().any(|a| Self::same_session_id(a, &sid)) {
                            connected.insert(sid);
                        }
                    }
                }
                RuntimeKind::Claude => {
                    let active = cached.claude.active_worker_session_ids();
                    for sid in ids {
                        if active.iter().any(|a| Self::same_session_id(a, &sid)) {
                            connected.insert(sid);
                        }
                    }
                }
            }
        }
        Ok(connected)
    }

    /// Return all currently active hosted/managed session IDs across Codex, ACP, and Claude workers.
    pub fn active_managed_session_ids(&self) -> Vec<String> {
        let cached = self.snapshot_adapters();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (kind, ids) in [
            (
                RuntimeKind::Codex,
                cached.codex.active_managed_session_ids(),
            ),
            (
                RuntimeKind::Antigravity,
                cached.agy.active_worker_session_ids(),
            ),
            (RuntimeKind::Grok, cached.grok.active_worker_session_ids()),
            (
                RuntimeKind::Claude,
                cached.claude.active_worker_session_ids(),
            ),
        ] {
            for sid in ids {
                self.remember_session_runtime(&sid, kind);
                let key = sid.to_ascii_lowercase();
                if seen.insert(key) {
                    out.push(sid);
                }
            }
        }
        out
    }

    pub async fn list_sessions(
        &self,
        kind: RuntimeKind,
        cwd: Option<&str>,
    ) -> RuntimeResult<Vec<SessionInfo>> {
        let cached = self.snapshot_adapters();
        let sessions = match kind {
            RuntimeKind::Codex => cached.codex.list_sessions(cwd).await?,
            RuntimeKind::Antigravity => cached.agy.list_sessions(cwd).await?,
            RuntimeKind::Grok => cached.grok.list_sessions(cwd).await?,
            RuntimeKind::Claude => cached
                .claude
                .list_sessions_async(cwd)
                .await
                .into_iter()
                .map(|c| SessionInfo {
                    id: c.id,
                    runtime: RuntimeKind::Claude,
                    provider: "claude".into(),
                    name: c.name,
                    status: match c.status.as_str() {
                        "active" | "busy" => SessionStatus::Active,
                        "idle" => SessionStatus::Idle,
                        "offline" => SessionStatus::Offline,
                        "error" => SessionStatus::Error,
                        _ => SessionStatus::Unavailable,
                    },
                    archived: false,
                    model: c.model,
                    reasoning_effort: None,
                    cwd: c.cwd,
                    updated_at: None,
                    extra: Value::Null,
                })
                .collect(),
        };
        for s in &sessions {
            self.remember_session_runtime(&s.id, kind);
        }
        Ok(sessions)
    }

    pub async fn list_models(
        &self,
        kind: RuntimeKind,
        session_id: Option<&str>,
    ) -> RuntimeResult<Vec<ModelInfo>> {
        let cached = self.snapshot_adapters();
        match kind {
            RuntimeKind::Codex => cached.codex.list_models(session_id).await,
            RuntimeKind::Antigravity => cached.agy.list_models(session_id).await,
            RuntimeKind::Grok => cached.grok.list_models(session_id).await,
            RuntimeKind::Claude => {
                let raw_models =
                    if let Some(sid) = session_id {
                        cached
                            .claude
                            .model_catalog(sid)
                            .await
                            .map(|c| c.models)
                            .map_err(|e| RuntimeError::Disconnected {
                                runtime: "claude".into(),
                                message: e.to_string(),
                            })?
                    } else {
                        cached.claude.list_models().await.map_err(|e| {
                            RuntimeError::Disconnected {
                                runtime: "claude".into(),
                                message: e.to_string(),
                            }
                        })?
                    };
                Ok(raw_models
                    .into_iter()
                    .map(|m| ModelInfo {
                        model_id: m.model,
                        name: m.display_name,
                        description: m.description,
                        default_reasoning_effort: m.default_reasoning_effort,
                        supported_reasoning_efforts: m.supported_reasoning_efforts,
                        is_default: false,
                    })
                    .collect())
            }
        }
    }

    pub async fn list_session_model_options(
        &self,
        kind: RuntimeKind,
        include_all: bool,
    ) -> RuntimeResult<Vec<SessionModelOption>> {
        let mut options: Vec<SessionModelOption> = self
            .list_models(kind, None)
            .await?
            .into_iter()
            .map(SessionModelOption::from)
            .collect();
        let allowed = self.allowed_models(kind);
        if include_all {
            let selectable_ids: Vec<String> = if allowed.is_empty() {
                options.iter().map(|o| o.model.clone()).collect()
            } else {
                filter_allowed_models(&options, &allowed)
                    .into_iter()
                    .map(|o| o.model)
                    .collect()
            };
            self.decorate_model_options(kind, &mut options, &selectable_ids);
            Ok(options)
        } else {
            let mut filtered = filter_allowed_models(&options, &allowed);
            let selectable_ids: Vec<String> = filtered.iter().map(|o| o.model.clone()).collect();
            self.decorate_model_options(kind, &mut filtered, &selectable_ids);
            Ok(filtered)
        }
    }

    pub async fn model_catalog(
        &self,
        kind: RuntimeKind,
        session_id: &str,
        cwd: Option<&str>,
        stored_model: Option<&str>,
        stored_provider: Option<&str>,
    ) -> RuntimeResult<SessionModelCatalog> {
        self.model_catalog_with_effort(kind, session_id, cwd, stored_model, stored_provider, None)
            .await
    }

    pub async fn model_catalog_with_effort(
        &self,
        kind: RuntimeKind,
        session_id: &str,
        cwd: Option<&str>,
        stored_model: Option<&str>,
        stored_provider: Option<&str>,
        stored_reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionModelCatalog> {
        self.remember_session_runtime(session_id, kind);
        let cached = self.snapshot_adapters();
        let catalog = match kind {
            RuntimeKind::Antigravity => {
                let (current_model, current_effort, models) = cached
                    .agy
                    .session_model_state_with_effort(session_id, cwd, stored_reasoning_effort)
                    .await?;
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: "antigravity".to_string(),
                    current_model: current_model.or_else(|| stored_model.map(ToOwned::to_owned)),
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Grok => {
                let (current_model, current_effort, models) = cached
                    .grok
                    .session_model_state_with_effort(session_id, cwd, stored_reasoning_effort)
                    .await?;
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: "grok".to_string(),
                    current_model: current_model.or_else(|| stored_model.map(ToOwned::to_owned)),
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Codex => {
                let thread_info =
                    cached
                        .codex
                        .read_thread(session_id)
                        .await
                        .map_err(|err| match err {
                            RuntimeError::SessionUnavailable { .. }
                            | RuntimeError::RpcRejected { .. } => RuntimeError::RpcRejected {
                                runtime: "codex".into(),
                                code: -32000,
                                message: "会话当前不可用".into(),
                                data: Some(
                                    json!({ "confluaCode": "session_model_target_unavailable" }),
                                ),
                            },
                            other => other,
                        })?;
                if !thread_info.is_usable() {
                    return Err(RuntimeError::RpcRejected {
                        runtime: "codex".into(),
                        code: -32000,
                        message: "会话当前不可用".into(),
                        data: Some(json!({ "confluaCode": "session_model_target_unavailable" })),
                    });
                }
                let provider = if !thread_info.provider.trim().is_empty() {
                    thread_info.provider.clone()
                } else {
                    stored_provider
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| "openai".to_string())
                };
                let mut models = cached
                    .codex
                    .list_models_for_provider(Some(&provider))
                    .await?;
                if models.is_empty() {
                    models = cached.codex.list_models_for_provider(None).await?;
                }
                let current_model = thread_info
                    .model
                    .clone()
                    .or_else(|| stored_model.map(ToOwned::to_owned));
                let current_effort = thread_info.reasoning_effort.clone();
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider,
                    current_model,
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Claude => {
                let c = cached
                    .claude
                    .model_catalog_with_cwd_and_effort(
                        session_id,
                        cwd,
                        stored_reasoning_effort.map(ToOwned::to_owned),
                    )
                    .await
                    .map_err(|e| RuntimeError::Disconnected {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                SessionModelCatalog {
                    session_id: c.session_id,
                    provider: c.provider,
                    current_model: c
                        .current_model
                        .or_else(|| stored_model.map(ToOwned::to_owned)),
                    current_model_display_name: None,
                    current_reasoning_effort: c.current_reasoning_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: c
                        .models
                        .into_iter()
                        .map(|m| SessionModelOption {
                            id: m.id,
                            model: m.model,
                            display_name: m.display_name,
                            description: m.description,
                            default_reasoning_effort: m.default_reasoning_effort,
                            supported_reasoning_efforts: m.supported_reasoning_efforts,
                            is_default: false,
                            configured_reasoning_effort: None,
                            effective_reasoning_effort: None,
                        })
                        .collect(),
                }
            }
        };
        let mut filtered = apply_allowed_models_to_catalog(catalog, &self.allowed_models(kind));
        let selectable_ids: Vec<String> = filtered.models.iter().map(|o| o.model.clone()).collect();
        self.decorate_model_options(kind, &mut filtered.models, &selectable_ids);
        Ok(filtered)
    }

    pub async fn update_member_model_catalog(
        &self,
        kind: RuntimeKind,
        session_id: &str,
        cwd: Option<&str>,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionModelCatalog> {
        self.remember_session_runtime(session_id, kind);
        let cached = self.snapshot_adapters();
        let catalog = match kind {
            RuntimeKind::Antigravity => {
                let (current_model, current_effort, models) = cached
                    .agy
                    .update_session_model_state(session_id, cwd, model, reasoning_effort)
                    .await?;
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: "antigravity".to_string(),
                    current_model,
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Grok => {
                let (current_model, current_effort, models) = cached
                    .grok
                    .update_session_model_state(session_id, cwd, model, reasoning_effort)
                    .await?;
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: "grok".to_string(),
                    current_model,
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Codex => {
                let updated = cached
                    .codex
                    .update_session_model_with_cwd(session_id, cwd, model, reasoning_effort)
                    .await?;
                let mut models = cached
                    .codex
                    .list_models_for_provider(Some(&updated.provider))
                    .await?;
                if models.is_empty() {
                    models = cached.codex.list_models_for_provider(None).await?;
                }
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: updated.provider,
                    current_model: updated.model.or_else(|| model.map(ToOwned::to_owned)),
                    current_model_display_name: None,
                    current_reasoning_effort: updated
                        .reasoning_effort
                        .or_else(|| reasoning_effort.map(ToOwned::to_owned)),
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Claude => {
                let target_model = model.ok_or_else(|| RuntimeError::Configuration {
                    runtime: "claude".into(),
                    message: "Model is required for Claude session update".into(),
                })?;
                let c = cached
                    .claude
                    .update_model(session_id, cwd, target_model, reasoning_effort)
                    .await
                    .map_err(|e| match e {
                        ClaudeError::Rejected(msg) => {
                            let code = if msg.contains("session_model_not_available") {
                                "session_model_not_available"
                            } else {
                                "session_model_update_rejected"
                            };
                            RuntimeError::RpcRejected {
                                runtime: "claude".into(),
                                code: -32602,
                                message: msg,
                                data: Some(json!({ "confluaCode": code })),
                            }
                        }
                        ClaudeError::Timeout(msg) => RuntimeError::SubmissionUnknown {
                            runtime: "claude".into(),
                            method: "model_update".into(),
                            message: msg,
                        },
                        other => RuntimeError::Disconnected {
                            runtime: "claude".into(),
                            message: other.to_string(),
                        },
                    })?;
                SessionModelCatalog {
                    session_id: c.session_id,
                    provider: c.provider,
                    current_model: c.current_model,
                    current_model_display_name: None,
                    current_reasoning_effort: c.current_reasoning_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: c
                        .models
                        .into_iter()
                        .map(|m| SessionModelOption {
                            id: m.id,
                            model: m.model,
                            display_name: m.display_name,
                            description: m.description,
                            default_reasoning_effort: m.default_reasoning_effort,
                            supported_reasoning_efforts: m.supported_reasoning_efforts,
                            is_default: false,
                            configured_reasoning_effort: None,
                            effective_reasoning_effort: None,
                        })
                        .collect(),
                }
            }
        };
        let mut filtered = apply_allowed_models_to_catalog(catalog, &self.allowed_models(kind));
        let selectable_ids: Vec<String> = filtered.models.iter().map(|o| o.model.clone()).collect();
        self.decorate_model_options(kind, &mut filtered.models, &selectable_ids);
        Ok(filtered)
    }

    pub async fn create_session(
        &self,
        kind: RuntimeKind,
        working_path: &str,
        model: Option<&str>,
        effort: Option<&str>,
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
                    .create_session(
                        working_path,
                        eff_model
                            .clone()
                            .unwrap_or_else(|| "claude-sonnet-4-5".to_string()),
                        eff_effort.clone(),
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
                    .create_session(working_path, eff_model.as_deref(), eff_effort.as_deref())
                    .await?
            }
            RuntimeKind::Antigravity => {
                cached
                    .agy
                    .create_session(working_path, eff_model.as_deref(), eff_effort.as_deref())
                    .await?
            }
            RuntimeKind::Grok => {
                cached
                    .grok
                    .create_session(working_path, eff_model.as_deref(), eff_effort.as_deref())
                    .await?
            }
        };
        self.remember_session_runtime(&info.id, kind);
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

        match kind {
            RuntimeKind::Codex => {
                // Real Codex turn/item/plan/error events stream via `CodexTerminalBridge`
                // notifications and `ensure_stream_ready` backfill; never fabricate synthetic
                // `TurnStarted`/`TurnFinished` on queue/steer submission.
                cached.codex.deliver(request).await
            }
            RuntimeKind::Antigravity | RuntimeKind::Grok => {
                // `ManagedAcpSession::submit_prompt` routes `prompt_submitted`, `session_update`,
                // and `prompt_finished` (including send failures and disconnect) through
                // `AcpEventNormalizer` under one unified `turn_id`.
                match kind {
                    RuntimeKind::Antigravity => cached.agy.deliver(request).await,
                    _ => cached.grok.deliver(request).await,
                }
            }
            RuntimeKind::Claude => {
                let worker = cached
                    .claude
                    .ensure_worker(
                        &request.target_session_id,
                        Some(&request.workspace_path),
                        None,
                        request.preferred_reasoning_effort.clone(),
                    )
                    .await
                    .map_err(|e| RuntimeError::SessionUnavailable {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                let mut blocks = vec![json!({ "type": "text", "text": request.render_text() })];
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
        let kind = self.runtime_for_session(session_id);
        let cached = self.snapshot_adapters();
        match kind {
            RuntimeKind::Codex => cached
                .codex
                .resume_thread_structured_with_effort(session_id, cwd, stored_reasoning_effort)
                .await
                .map_err(SessionResumeError::from),
            RuntimeKind::Antigravity => cached
                .agy
                .resume_session_info_with_effort(session_id, cwd, stored_reasoning_effort)
                .await
                .map_err(|err| {
                    Self::map_acp_resume_error(RuntimeKind::Antigravity, session_id, err)
                }),
            RuntimeKind::Grok => cached
                .grok
                .resume_session_info_with_effort(session_id, cwd, stored_reasoning_effort)
                .await
                .map_err(|err| Self::map_acp_resume_error(RuntimeKind::Grok, session_id, err)),
            RuntimeKind::Claude => {
                let info = cached
                    .claude
                    .resume_session_with_effort(
                        session_id,
                        Some(cwd),
                        stored_reasoning_effort.map(ToOwned::to_owned),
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

    fn map_acp_resume_error(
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
                    .ensure_worker(
                        session_id,
                        None,
                        model.map(ToOwned::to_owned),
                        reasoning_effort.map(ToOwned::to_owned),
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

    fn canonical_skill_targets(runtimes: &[RuntimeKind]) -> Vec<RuntimeKind> {
        let mut targets: Vec<RuntimeKind> = Vec::new();
        for &rt in runtimes {
            if !targets.contains(&rt) {
                targets.push(rt);
            }
        }
        targets.sort_by_key(|k| k.as_str());
        targets
    }

    fn get_cached_skills(&self, key: &SkillsCacheKey) -> Option<Vec<SkillOption>> {
        self.skills_cache.lock().ok().and_then(|cache| {
            cache
                .get(key)
                .filter(|(ts, _)| ts.elapsed() < SKILL_DISCOVERY_CACHE_TTL)
                .map(|(_, skills)| skills.clone())
        })
    }

    fn put_cached_skills(&self, key: SkillsCacheKey, skills: &[SkillOption]) {
        if let Ok(mut cache) = self.skills_cache.lock() {
            if cache.len() >= MAX_SKILL_DISCOVERY_CACHE_ENTRIES && !cache.contains_key(&key) {
                cache.clear();
            }
            cache.insert(key, (Instant::now(), skills.to_vec()));
        }
    }

    pub fn list_channel_skills(&self, workspace_path: &str) -> Vec<SkillOption> {
        self.list_channel_skills_for_runtimes(workspace_path, &[], false)
    }

    /// Discover channel skills for the requested target runtimes, matching Python
    /// `RouterAdapter.list_skills` and `infrastructure/runtimes/skills.py`:
    /// - Empty `runtimes`: fallback mode (`.agents/skills` in workspace + bundled Conflua plugin skills).
    /// - Single runtime: skills available to that runtime across workspace, user home, system, and plugins.
    /// - Multiple runtimes: intersection by canonical lowercase skill name across all target runtimes,
    ///   selecting the freshest entry via `is_newer` and sorting `repo` before global then by name.
    pub fn list_channel_skills_for_runtimes(
        &self,
        workspace_path: &str,
        runtimes: &[RuntimeKind],
        force_reload: bool,
    ) -> Vec<SkillOption> {
        let targets = Self::canonical_skill_targets(runtimes);
        let cache_key = (workspace_path.to_string(), targets.clone());
        if !force_reload {
            if let Some(hit) = self.get_cached_skills(&cache_key) {
                return hit;
            }
        }
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        let skills = discover_channel_skills_with_home(workspace_path, &targets, home.as_deref());
        self.put_cached_skills(cache_key, &skills);
        skills
    }

    /// Async variant of [`Self::list_channel_skills_for_runtimes`] that offloads disk `SKILL.md`
    /// scanning to `tokio::task::spawn_blocking` with an 8s TTL cache (`force_reload=true` bypasses
    /// the cache) and queries Codex live `skills/list(forceReload)` when Codex is among target runtimes.
    pub async fn list_channel_skills_for_runtimes_async(
        &self,
        workspace_path: &str,
        runtimes: &[RuntimeKind],
        force_reload: bool,
    ) -> Vec<SkillOption> {
        let targets = Self::canonical_skill_targets(runtimes);
        let cache_key = (workspace_path.to_string(), targets.clone());
        if !force_reload {
            if let Some(hit) = self.get_cached_skills(&cache_key) {
                return hit;
            }
        }

        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        if !targets.contains(&RuntimeKind::Codex) {
            let ws_owned = workspace_path.to_string();
            let targets_owned = targets;
            let skills = tokio::task::spawn_blocking(move || {
                discover_channel_skills_with_home(&ws_owned, &targets_owned, home.as_deref())
            })
            .await
            .unwrap_or_default();
            self.put_cached_skills(cache_key, &skills);
            return skills;
        }

        let cached = self.snapshot_adapters();
        let codex_live = match cached.codex.list_skills(workspace_path, force_reload).await {
            Ok(skills) if !skills.is_empty() => Some(skills),
            Ok(_) => None,
            Err(err) => {
                tracing::warn!(
                    workspace_path,
                    error = %err,
                    "Codex live skills/list unavailable; falling back to local disk discovery"
                );
                None
            }
        };

        let Some(live_skills) = codex_live else {
            let ws_owned = workspace_path.to_string();
            let targets_owned = targets;
            let skills = tokio::task::spawn_blocking(move || {
                discover_channel_skills_with_home(&ws_owned, &targets_owned, home.as_deref())
            })
            .await
            .unwrap_or_default();
            self.put_cached_skills(cache_key, &skills);
            return skills;
        };

        let ws_owned = workspace_path.to_string();
        let targets_owned = targets;
        let skills = tokio::task::spawn_blocking(move || {
            let disk_codex = discover_single_runtime_skills(
                &ws_owned,
                RuntimeKind::Codex,
                home.as_deref(),
                true,
            );
            let mut codex_merged: HashMap<String, DiscoveredSkill> = HashMap::new();
            for option in live_skills {
                if !option.enabled {
                    continue;
                }
                let key = option.name.to_lowercase();
                let meta = disk_codex.get(&key);
                let enriched = DiscoveredSkill {
                    option,
                    version_raw: meta.and_then(|m| m.version_raw.clone()),
                    mtime: meta.and_then(|m| m.mtime),
                    is_bundled: meta.is_some_and(|m| m.is_bundled),
                };
                let replace = match codex_merged.get(&key) {
                    None => true,
                    Some(current) => is_newer(&enriched, current),
                };
                if replace {
                    codex_merged.insert(key, enriched);
                }
            }
            let codex_auth_ids: HashMap<String, String> = codex_merged
                .iter()
                .filter(|(_, item)| item.option.enabled)
                .map(|(k, item)| (k.clone(), item.option.id.clone()))
                .collect();

            if targets_owned.len() == 1 {
                return sort_skill_options(codex_merged.into_values().map(|d| d.option).collect());
            }

            let per_runtime: Vec<HashMap<String, DiscoveredSkill>> = targets_owned
                .iter()
                .map(|&rt| {
                    if rt == RuntimeKind::Codex {
                        codex_merged.clone()
                    } else {
                        discover_single_runtime_skills(&ws_owned, rt, home.as_deref(), true)
                    }
                })
                .collect();
            let Some((first, rest)) = per_runtime.split_first() else {
                return Vec::new();
            };
            let mut intersected = Vec::new();
            for (key, first_item) in first {
                if rest.iter().all(|m| m.contains_key(key)) {
                    let mut winner = first_item;
                    for other in rest {
                        if let Some(cand) = other.get(key) {
                            if is_newer(cand, winner) {
                                winner = cand;
                            }
                        }
                    }
                    let mut opt = winner.option.clone();
                    if let Some(auth_id) = codex_auth_ids.get(key) {
                        opt.id = auth_id.clone();
                    }
                    intersected.push(opt);
                }
            }
            sort_skill_options(intersected)
        })
        .await
        .unwrap_or_default();
        self.put_cached_skills(cache_key, &skills);
        skills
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

fn qualify_plugin_skills(
    mut skills: Vec<DiscoveredSkill>,
    plugin_name: &str,
) -> Vec<DiscoveredSkill> {
    let prefix = format!("{plugin_name}:");
    for item in &mut skills {
        if !item.option.name.starts_with(&prefix) {
            item.option.name = format!("{prefix}{}", item.option.name);
            item.option.display_name = item.option.name.clone();
            item.option.id = make_local_skill_id(
                &item.option.scope,
                &item.option.source,
                item.option.plugin_id.as_deref(),
                &item.option.name,
                item.option.path.as_deref(),
            );
        }
    }
    skills
}

fn runtime_home_dir(base_home: &std::path::Path, kind: RuntimeKind, use_env: bool) -> PathBuf {
    let env_override = |var: &str| -> Option<PathBuf> {
        if !use_env {
            return None;
        }
        let raw = std::env::var(var).ok()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(rest) = trimmed.strip_prefix("~/") {
            Some(base_home.join(rest))
        } else {
            Some(PathBuf::from(trimmed))
        }
    };
    match kind {
        RuntimeKind::Codex => {
            env_override("CODEX_HOME").unwrap_or_else(|| base_home.join(".codex"))
        }
        RuntimeKind::Claude => {
            env_override("CLAUDE_CONFIG_DIR").unwrap_or_else(|| base_home.join(".claude"))
        }
        RuntimeKind::Grok => env_override("GROK_HOME").unwrap_or_else(|| base_home.join(".grok")),
        RuntimeKind::Antigravity => env_override("AGY_CONFIG_DIR")
            .or_else(|| env_override("GEMINI_CONFIG_DIR"))
            .unwrap_or_else(|| base_home.join(".gemini").join("config")),
    }
}

fn discover_antigravity_plugins(agy_home: &std::path::Path) -> Vec<DiscoveredSkill> {
    let mut out = Vec::new();
    let config_plugins = std::fs::read_to_string(agy_home.join("config.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("plugins").cloned());
    let Ok(entries) = std::fs::read_dir(agy_home.join("plugins")) else {
        return out;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        if dir_name.starts_with('.') {
            continue;
        }
        let disabled = config_plugins
            .as_ref()
            .and_then(|p| p.get(&dir_name))
            .and_then(|e| e.get("enabled"))
            .and_then(Value::as_bool)
            == Some(false);
        if disabled {
            continue;
        }
        let skills_dir = dir.join("skills");
        if skills_dir.is_dir() {
            out.extend(qualify_plugin_skills(
                discover_skills_in_dir(&skills_dir, "user", "plugin", Some(&dir_name)),
                &dir_name,
            ));
        }
    }
    out
}

fn discover_claude_plugins(claude_home: &std::path::Path) -> Vec<DiscoveredSkill> {
    let mut out = Vec::new();
    let installed_path = claude_home.join("plugins").join("installed_plugins.json");
    let Some(plugins_obj) = std::fs::read_to_string(&installed_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("plugins").and_then(Value::as_object).cloned())
    else {
        return out;
    };
    let enabled_plugins = std::fs::read_to_string(claude_home.join("settings.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("enabledPlugins").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    let mut keys: Vec<String> = plugins_obj.keys().cloned().collect();
    keys.sort();
    for plugin_key in keys {
        if enabled_plugins.get(&plugin_key).and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let Some(entries) = plugins_obj.get(&plugin_key).and_then(Value::as_array) else {
            continue;
        };
        let install_dir = entries.iter().rev().find_map(|entry| {
            let p = entry
                .get("installPath")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let path = PathBuf::from(p);
            path.is_dir().then_some(path)
        });
        let Some(install_dir) = install_dir else {
            continue;
        };
        let plugin_name = plugin_key.split('@').next().unwrap_or(&plugin_key);
        let skills_dir = install_dir.join("skills");
        if skills_dir.is_dir() {
            out.extend(qualify_plugin_skills(
                discover_skills_in_dir(&skills_dir, "user", "plugin", Some(&plugin_key)),
                plugin_name,
            ));
        }
    }
    out
}

fn discover_codex_plugins(codex_home: &std::path::Path) -> Vec<DiscoveredSkill> {
    let mut out = Vec::new();
    let cache_root = codex_home.join("plugins").join("cache");
    let Ok(marketplaces) = std::fs::read_dir(&cache_root) else {
        return out;
    };
    for mp in marketplaces.flatten() {
        let mp_dir = mp.path();
        let mp_name = mp.file_name().to_string_lossy().to_string();
        if !mp_dir.is_dir() || mp_name.starts_with('.') {
            continue;
        }
        let Ok(plugins) = std::fs::read_dir(&mp_dir) else {
            continue;
        };
        for plugin in plugins.flatten() {
            let plugin_dir = plugin.path();
            let plugin_name = plugin.file_name().to_string_lossy().to_string();
            if !plugin_dir.is_dir() || plugin_name.starts_with('.') {
                continue;
            }
            let Ok(versions) = std::fs::read_dir(&plugin_dir) else {
                continue;
            };
            let mut version_dirs: Vec<PathBuf> = versions
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_dir()
                        && !p
                            .file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                })
                .collect();
            version_dirs.sort();
            if let Some(active) = version_dirs.last() {
                let skills_dir = active.join("skills");
                if skills_dir.is_dir() {
                    let plugin_key = format!("{plugin_name}@{mp_name}");
                    out.extend(qualify_plugin_skills(
                        discover_skills_in_dir(&skills_dir, "user", "plugin", Some(&plugin_key)),
                        &plugin_name,
                    ));
                }
            }
        }
    }
    out
}

fn discover_grok_plugins(grok_home: &std::path::Path) -> Vec<DiscoveredSkill> {
    let mut out = Vec::new();
    let registry_path = grok_home.join("installed-plugins").join("registry.json");
    let Some(repos) = std::fs::read_to_string(&registry_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("repos").and_then(Value::as_object).cloned())
    else {
        return out;
    };
    let mut keys: Vec<String> = repos.keys().cloned().collect();
    keys.sort();
    for key in keys {
        let Some(entry) = repos.get(&key).and_then(Value::as_object) else {
            continue;
        };
        let Some(raw_path) = entry
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let root = PathBuf::from(raw_path);
        if !root.is_dir() {
            continue;
        }
        let plugin_name = entry
            .get("plugins")
            .and_then(Value::as_object)
            .and_then(|m| m.keys().next().cloned())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                root.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| key.clone())
            });
        let skills_dir = root.join("skills");
        if skills_dir.is_dir() {
            out.extend(qualify_plugin_skills(
                discover_skills_in_dir(&skills_dir, "user", "plugin", Some(&plugin_name)),
                &plugin_name,
            ));
        }
    }
    out
}

fn discover_bundled_skills() -> Vec<DiscoveredSkill> {
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    let Some(plugin_dir) = resolve_bundled_plugin_dir(exe.as_deref(), cwd.as_deref()) else {
        return Vec::new();
    };
    let skills_dir = plugin_dir.join("skills");
    if !skills_dir.is_dir() {
        return Vec::new();
    }
    let mut discovered = qualify_plugin_skills(
        discover_skills_in_dir(&skills_dir, "user", "plugin", Some("conflua")),
        "conflua",
    );
    for item in &mut discovered {
        item.is_bundled = true;
    }
    discovered
}

fn discover_single_runtime_skills(
    workspace_path: &str,
    runtime: RuntimeKind,
    home: Option<&std::path::Path>,
    use_env_overrides: bool,
) -> HashMap<String, DiscoveredSkill> {
    let ws = std::path::Path::new(workspace_path);
    let mut candidates = Vec::new();
    if ws.is_dir() {
        candidates.extend(discover_skills_in_dir(
            &ws.join(".agents").join("skills"),
            "repo",
            "repo",
            None,
        ));
        candidates.extend(discover_skills_in_dir(
            &workspace_skills_dir(ws, runtime),
            "repo",
            "repo",
            None,
        ));
    }
    if let Some(base_home) = home {
        candidates.extend(discover_skills_in_dir(
            &base_home.join(".agents").join("skills"),
            "user",
            "user",
            None,
        ));
        let rt_home = runtime_home_dir(base_home, runtime, use_env_overrides);
        candidates.extend(discover_skills_in_dir(
            &rt_home.join("skills"),
            "user",
            "user",
            None,
        ));
        match runtime {
            RuntimeKind::Antigravity => {
                if let Some(parent) = rt_home.parent() {
                    candidates.extend(discover_skills_in_dir(
                        &parent
                            .join("antigravity-cli")
                            .join("builtin")
                            .join("skills"),
                        "system",
                        "system",
                        None,
                    ));
                }
                candidates.extend(discover_antigravity_plugins(&rt_home));
            }
            RuntimeKind::Codex => {
                candidates.extend(discover_skills_in_dir(
                    &rt_home.join("skills").join(".system"),
                    "system",
                    "system",
                    None,
                ));
                candidates.extend(discover_codex_plugins(&rt_home));
            }
            RuntimeKind::Claude => {
                candidates.extend(discover_claude_plugins(&rt_home));
            }
            RuntimeKind::Grok => {
                candidates.extend(discover_grok_plugins(&rt_home));
            }
        }
    }

    let mut selected: HashMap<String, DiscoveredSkill> = HashMap::new();
    for cand in candidates {
        if !cand.option.enabled {
            continue;
        }
        let key = cand.option.name.to_lowercase();
        let replace = match selected.get(&key) {
            None => true,
            Some(current) => is_newer(&cand, current),
        };
        if replace {
            selected.insert(key, cand);
        }
    }
    selected
}

fn sort_skill_options(mut skills: Vec<SkillOption>) -> Vec<SkillOption> {
    skills.sort_by(|a, b| {
        let rank = |s: &str| if s == "repo" { 0u8 } else { 1u8 };
        (rank(&a.scope), a.name.to_lowercase()).cmp(&(rank(&b.scope), b.name.to_lowercase()))
    });
    skills
}

fn discover_channel_skills_with_home(
    workspace_path: &str,
    runtimes: &[RuntimeKind],
    home: Option<&std::path::Path>,
) -> Vec<SkillOption> {
    discover_channel_skills_impl(workspace_path, runtimes, home, true)
}

fn discover_channel_skills_impl(
    workspace_path: &str,
    runtimes: &[RuntimeKind],
    home: Option<&std::path::Path>,
    use_env_overrides: bool,
) -> Vec<SkillOption> {
    if runtimes.is_empty() {
        let ws = std::path::Path::new(workspace_path);
        let mut fallback = Vec::new();
        if ws.is_dir() {
            fallback.extend(discover_skills_in_dir(
                &ws.join(".agents").join("skills"),
                "repo",
                "repo",
                None,
            ));
        }
        fallback.extend(discover_bundled_skills());
        let enabled_only: Vec<DiscoveredSkill> =
            fallback.into_iter().filter(|d| d.option.enabled).collect();
        return deduplicate_skills(enabled_only);
    }

    if runtimes.len() == 1 {
        let map =
            discover_single_runtime_skills(workspace_path, runtimes[0], home, use_env_overrides);
        return sort_skill_options(map.into_values().map(|d| d.option).collect());
    }

    let mut ordered = runtimes.to_vec();
    ordered.sort_by_key(|k| k.as_str());
    ordered.dedup();

    let per_runtime: Vec<HashMap<String, DiscoveredSkill>> = ordered
        .iter()
        .map(|&rt| discover_single_runtime_skills(workspace_path, rt, home, use_env_overrides))
        .collect();

    let Some((first, rest)) = per_runtime.split_first() else {
        return Vec::new();
    };
    let mut intersected = Vec::new();
    for (key, first_item) in first {
        if rest.iter().all(|m| m.contains_key(key)) {
            let mut winner = first_item;
            for other in rest {
                if let Some(cand) = other.get(key) {
                    if is_newer(cand, winner) {
                        winner = cand;
                    }
                }
            }
            intersected.push(winner.option.clone());
        }
    }
    sort_skill_options(intersected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn write_skill(root: &std::path::Path, rel: &str, name: &str, desc: &str) {
        let dir = root.join(rel).join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {desc}\n---\nbody\n"),
        )
        .unwrap();
    }

    #[test]
    fn snapshot_adapters_reads_preferences_once_per_call() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir = tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let prefs_fn: PreferencesSnapshotFn = Arc::new(move || {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            StoredPreferences::default()
        });
        let mgr = RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
            prefs_fn,
        );

        let _ = mgr.snapshot_adapters();
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "snapshot_adapters must invoke prefs_fn only once for all 4 runtimes"
        );
        let _ = mgr.snapshot_adapters();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn multi_runtime_skills_computes_exact_intersection_and_excludes_runtime_exclusive() {
        let dir = tempdir().unwrap();
        let ws = dir.path().join("workspace");
        let home = dir.path().join("home");
        fs::create_dir_all(&ws).unwrap();
        fs::create_dir_all(&home).unwrap();

        write_skill(&ws, ".agents/skills", "shared-skill", "shared");
        write_skill(&ws, ".claude/skills", "claude-only", "claude");
        write_skill(&ws, ".codex/skills", "codex-only", "codex");
        write_skill(&home, ".agents/skills", "global-shared", "global");

        let ws_str = ws.to_string_lossy().to_string();

        // Single runtime: claude sees shared + claude-only + global-shared
        let claude_names: Vec<String> =
            discover_channel_skills_impl(&ws_str, &[RuntimeKind::Claude], Some(&home), false)
                .into_iter()
                .map(|s| s.name)
                .collect();
        assert_eq!(
            claude_names,
            vec!["claude-only", "shared-skill", "global-shared"]
        );

        // Single runtime: codex sees shared + codex-only + global-shared
        let codex_names: Vec<String> =
            discover_channel_skills_impl(&ws_str, &[RuntimeKind::Codex], Some(&home), false)
                .into_iter()
                .map(|s| s.name)
                .collect();
        assert_eq!(
            codex_names,
            vec!["codex-only", "shared-skill", "global-shared"]
        );

        // Intersection: claude ∩ codex excludes both claude-only and codex-only
        let both_names: Vec<String> = discover_channel_skills_impl(
            &ws_str,
            &[RuntimeKind::Claude, RuntimeKind::Codex],
            Some(&home),
            false,
        )
        .into_iter()
        .map(|s| s.name)
        .collect();
        assert_eq!(both_names, vec!["shared-skill", "global-shared"]);

        // Empty runtimes fallback includes workspace .agents/skills and excludes runtime-exclusive
        let fallback_names: Vec<String> =
            discover_channel_skills_impl(&ws_str, &[], Some(&home), false)
                .into_iter()
                .map(|s| s.name)
                .collect();
        assert!(fallback_names.contains(&"shared-skill".to_string()));
        assert!(!fallback_names.contains(&"claude-only".to_string()));
        assert!(!fallback_names.contains(&"codex-only".to_string()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn create_session_for_antigravity_and_grok_uses_session_new_and_wires_runtime() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempdir().unwrap();
        let state_path = dir.path().join("mgr_acp_state.json");
        let lock_path = dir.path().join("mgr_acp_state.lock");
        fs::write(&state_path, r#"{"sessions":{}}"#).unwrap();

        let stub_script = dir.path().join("strict-acp-cli");
        let body = format!(
            r#"#!/usr/bin/env python3
import fcntl, json, sys, uuid
from pathlib import Path

STATE_FILE = Path({state:?})
LOCK_FILE = Path({lock:?})
is_grok = "agent" in sys.argv
thought_key = "reasoning_effort" if is_grok else "thought_level"
default_model = "grok-3-mini" if is_grok else "gemini-4-carbon"

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def update_state(fn):
    with LOCK_FILE.open("a+", encoding="utf-8") as lf:
        fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
        try:
            doc = json.loads(STATE_FILE.read_text(encoding="utf-8"))
            res = fn(doc)
            STATE_FILE.write_text(json.dumps(doc), encoding="utf-8")
            return res
        finally:
            fcntl.flock(lf.fileno(), fcntl.LOCK_UN)

def make_opts(rec):
    models = (
        [{{"value": "grok-3-mini"}}, {{"value": "grok-4"}}]
        if is_grok
        else [{{"value": "gemini-4-carbon"}}, {{"value": "gemini-4-neon"}}]
    )
    return [
        {{"id": "model", "currentValue": rec["model"], "options": models}},
        {{"id": thought_key, "currentValue": rec["effort"], "options": [{{"value": "low"}}, {{"value": "high"}}]}},
    ]

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialize":
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"protocolVersion": 1}}}})
    elif method == "session/new":
        def _new(doc):
            sid = str(uuid.uuid4())
            doc["sessions"][sid] = {{"model": default_model, "effort": "high"}}
            return sid
        sid = update_state(_new)
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": sid}}}})
    elif method == "session/resume":
        sid = str(params.get("sessionId") or "")
        rec = update_state(lambda doc: dict(doc["sessions"][sid]) if sid in doc["sessions"] else None)
        if rec is None:
            send({{"jsonrpc": "2.0", "id": req_id, "error": {{"code": -32000, "message": f"Failed to read session {{sid}}; retry, or load it with session/load"}}}})
        else:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{"configOptions": make_opts(rec)}}}})
    elif method == "session/set_config_option":
        sid = str(params.get("sessionId") or "")
        cid = params.get("configId")
        val = params.get("value")
        def _set(doc):
            rec = doc["sessions"][sid]
            if cid == "model":
                rec["model"] = val
            elif cid == thought_key:
                rec["effort"] = val
            return dict(rec)
        rec = update_state(_set)
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"configOptions": make_opts(rec)}}}})
    elif method == "session/prompt":
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
    else:
        if req_id is not None:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
"#,
            state = state_path.to_string_lossy(),
            lock = lock_path.to_string_lossy(),
        );
        fs::write(&stub_script, body).unwrap();
        let mut perms = fs::metadata(&stub_script).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&stub_script, perms).unwrap();

        let stub_path_str = stub_script.to_string_lossy().to_string();
        let prefs_fn: PreferencesSnapshotFn = Arc::new(move || {
            let mut prefs = StoredPreferences::default();
            let agents = conflua_domain::preferences::StoredAgentsPreferences {
                antigravity: Some(conflua_domain::preferences::AgentPreferences {
                    path: Some(stub_path_str.clone()),
                    permission: Some("full-access".into()),
                    ..Default::default()
                }),
                grok: Some(conflua_domain::preferences::AgentPreferences {
                    path: Some(stub_path_str.clone()),
                    permission: Some("full-access".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            prefs.agents = Some(agents);
            prefs
        });

        let mgr = RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
            prefs_fn,
        );

        let agy = mgr
            .create_session(
                RuntimeKind::Antigravity,
                "/tmp",
                Some("gemini-4-neon"),
                Some("low"),
            )
            .await
            .unwrap();
        assert_eq!(agy.runtime, RuntimeKind::Antigravity);
        assert_eq!(agy.model.as_deref(), Some("gemini-4-neon"));
        assert_eq!(agy.reasoning_effort.as_deref(), Some("low"));
        assert_eq!(agy.cwd.as_deref(), Some("/tmp"));
        assert_eq!(mgr.runtime_for_session(&agy.id), RuntimeKind::Antigravity);
        assert_eq!(
            mgr.inspect_session_presence(RuntimeKind::Antigravity, &agy.id)
                .await
                .0,
            SessionStatus::Idle
        );

        let grok = mgr
            .create_session(RuntimeKind::Grok, "/tmp", Some("grok-4"), Some("low"))
            .await
            .unwrap();
        assert_eq!(grok.runtime, RuntimeKind::Grok);
        assert_eq!(grok.model.as_deref(), Some("grok-4"));
        assert_eq!(grok.reasoning_effort.as_deref(), Some("low"));
        assert_eq!(grok.cwd.as_deref(), Some("/tmp"));
        assert_eq!(mgr.runtime_for_session(&grok.id), RuntimeKind::Grok);
        assert_eq!(
            mgr.inspect_session_presence(RuntimeKind::Grok, &grok.id)
                .await
                .0,
            SessionStatus::Idle
        );

        mgr.shutdown().await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn manager_normalizes_acp_turn_under_single_turn_id_and_backfills_codex_via_prepare() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let agy_stub = dir.path().join("stub-agy-norm.py");
        fs::write(
            &agy_stub,
            r#"#!/usr/bin/env python3
import json, sys, time

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": 1}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"sessionId": "acp-norm-1"}})
    elif method == "session/resume":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"configOptions": []}})
    elif method == "session/prompt":
        sid = params["sessionId"]
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "thinking..."}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": "tc-1", "title": "conflua.room_list", "kind": "mcp", "status": "in_progress", "rawInput": {"toolName": "room_list"}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "tc-1", "status": "completed", "rawOutput": {"rooms": [{"name": "Conflua"}]}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "just hi back"}}}})
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
    elif req_id is not None:
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
"#,
        )
        .unwrap();
        let mut perms = fs::metadata(&agy_stub).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&agy_stub, perms).unwrap();

        let codex_stub = dir.path().join("stub-codex-norm.py");
        fs::write(
            &codex_stub,
            r#"#!/usr/bin/env python3
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"serverInfo": {"name": "stub"}}})
    elif method == "initialized":
        continue
    elif method == "thread/read":
        tid = params["threadId"]
        send({"jsonrpc": "2.0", "id": req_id, "result": {"thread": {"id": tid, "modelProvider": "openai", "status": {"type": "idle"}}}})
    elif method == "thread/resume":
        tid = params["threadId"]
        send({"jsonrpc": "2.0", "id": req_id, "result": {"thread": {"id": tid, "modelProvider": "openai", "status": {"type": "idle"}}}})
    elif method == "thread/queue/add":
        cid = params.get("clientUserMessageId", "")
        send({"jsonrpc": "2.0", "id": req_id, "result": {"queuedSubmission": {"id": "qs-1", "clientUserMessageId": cid}}})
    elif method == "thread/turns/list":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"data": [
            {"id": "turn-hist-1", "status": "completed", "items": [
                {"type": "userMessage", "id": "u1", "content": [{"type": "text", "text": "hist prompt"}]},
                {"type": "agentMessage", "id": "a1", "text": "hist answer"}
            ]}
        ]}})
    elif req_id is not None:
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
"#,
        )
        .unwrap();
        let mut perms = fs::metadata(&codex_stub).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&codex_stub, perms).unwrap();

        let agy_path = agy_stub.to_string_lossy().to_string();
        let codex_path = codex_stub.to_string_lossy().to_string();
        let prefs_fn: PreferencesSnapshotFn = Arc::new(move || StoredPreferences {
            agents: Some(conflua_domain::preferences::StoredAgentsPreferences {
                antigravity: Some(conflua_domain::preferences::AgentPreferences {
                    path: Some(agy_path.clone()),
                    permission: Some("full-access".into()),
                    ..Default::default()
                }),
                codex: Some(conflua_domain::preferences::AgentPreferences {
                    path: Some(codex_path.clone()),
                    permission: Some("full-access".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        });

        let mgr = RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
            prefs_fn,
        );

        // 1. ACP turn: single turn_id across prompt/reasoning/tool/assistant/finished, zero "session/update"
        let agy = mgr
            .create_session(RuntimeKind::Antigravity, "/tmp", None, None)
            .await
            .unwrap();
        let req = DeliveryRequest {
            delivery_id: "del-acp-1".into(),
            channel_id: "ch-1".into(),
            message_seq: 1,
            sender: "user".into(),
            recipient: "agy".into(),
            target_session_id: agy.id.clone(),
            client_message_id: "cm-acp-1".into(),
            workspace_path: "/tmp".into(),
            content: "just hi".into(),
            refer_message_seq: None,
            capabilities: Vec::new(),
            images: Vec::new(),
            steer_if_active: false,
            preferred_reasoning_effort: None,
        };
        mgr.deliver(&req).await.unwrap();

        let mut agy_events = Vec::new();
        for _ in 0..40 {
            let sub = mgr.terminal_hub().subscribe_events(&agy.id).unwrap();
            agy_events = sub.initial_events.clone();
            if agy_events.iter().any(|e| {
                matches!(
                    e,
                    crate::terminal::TerminalActivityEvent::TurnFinished { .. }
                )
            }) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            agy_events.iter().any(|e| matches!(
                e,
                crate::terminal::TerminalActivityEvent::ReasoningDelta { .. }
            )),
            "expected reasoning delta in {agy_events:?}"
        );
        assert!(
            agy_events.iter().any(|e| matches!(
                e,
                crate::terminal::TerminalActivityEvent::ReasoningCompleted { .. }
            )),
            "expected closed reasoning stream in {agy_events:?}"
        );
        assert!(
            agy_events.iter().any(|e| matches!(
                e,
                crate::terminal::TerminalActivityEvent::AssistantCompleted { .. }
            )),
            "expected closed assistant stream in {agy_events:?}"
        );
        assert!(
            agy_events.iter().any(|e| matches!(
                e,
                crate::terminal::TerminalActivityEvent::TurnFinished {
                    status: crate::terminal::TerminalTurnStatus::Completed,
                    ..
                }
            )),
            "expected completed TurnFinished in {agy_events:?}"
        );
        let turn_ids: std::collections::HashSet<&str> = agy_events
            .iter()
            .filter_map(|e| match e {
                crate::terminal::TerminalActivityEvent::TurnStarted { turn_id, .. }
                | crate::terminal::TerminalActivityEvent::TurnFinished { turn_id, .. }
                | crate::terminal::TerminalActivityEvent::ReasoningDelta { turn_id, .. }
                | crate::terminal::TerminalActivityEvent::ReasoningCompleted { turn_id, .. }
                | crate::terminal::TerminalActivityEvent::AssistantDelta { turn_id, .. }
                | crate::terminal::TerminalActivityEvent::AssistantCompleted { turn_id, .. }
                | crate::terminal::TerminalActivityEvent::StepStarted { turn_id, .. }
                | crate::terminal::TerminalActivityEvent::StepFinished { turn_id, .. } => {
                    Some(turn_id.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            turn_ids.len(),
            1,
            "all ACP events must share one turn_id: {turn_ids:?}"
        );
        assert!(!turn_ids.contains("session/update"));

        // 2. Codex deliver does NOT fabricate synthetic TurnStarted/TurnFinished; prepare_terminal backfills history.
        mgr.remember_session_runtime("codex-th-1", RuntimeKind::Codex);
        let codex_req = DeliveryRequest {
            delivery_id: "del-codex-1".into(),
            channel_id: "ch-1".into(),
            message_seq: 2,
            sender: "user".into(),
            recipient: "codex".into(),
            target_session_id: "codex-th-1".into(),
            client_message_id: "cm-codex-1".into(),
            workspace_path: "/tmp".into(),
            content: "hello codex".into(),
            refer_message_seq: None,
            capabilities: Vec::new(),
            images: Vec::new(),
            steer_if_active: false,
            preferred_reasoning_effort: None,
        };
        mgr.deliver(&codex_req).await.unwrap();
        let before_prepare = mgr
            .terminal_hub()
            .subscribe_events("codex-th-1")
            .unwrap()
            .initial_events
            .clone();
        assert!(
            before_prepare.is_empty(),
            "Codex deliver must not fabricate synthetic turn events: {before_prepare:?}"
        );

        mgr.prepare_terminal(RuntimeKind::Codex, "codex-th-1")
            .await
            .unwrap();
        let after_prepare = mgr
            .terminal_hub()
            .subscribe_events("codex-th-1")
            .unwrap()
            .initial_events
            .clone();
        assert!(
            after_prepare.iter().any(|e| matches!(
                e,
                crate::terminal::TerminalActivityEvent::TurnStarted { turn_id, .. }
                if turn_id == "turn-hist-1"
            )),
            "prepare_terminal must seed backfill history: {after_prepare:?}"
        );
        assert!(
            after_prepare.iter().any(|e| matches!(
                e,
                crate::terminal::TerminalActivityEvent::TurnFinished { turn_id, .. }
                if turn_id == "turn-hist-1"
            )),
            "backfilled completed turn must include TurnFinished: {after_prepare:?}"
        );

        mgr.shutdown().await;
    }

    #[test]
    fn qualify_plugin_skills_produces_contract_compliant_skill_ids() {
        let dir = tempfile::tempdir().unwrap();
        let skill_dir = dir.path().join("skills").join("dbtalk");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: dbtalk\ndescription: SQL helper\n---\nbody",
        )
        .unwrap();

        let raw =
            discover_skills_in_dir(&dir.path().join("skills"), "user", "plugin", Some("dbtalk"));
        let qualified = qualify_plugin_skills(raw, "dbtalk");
        assert_eq!(qualified.len(), 1);
        assert_eq!(qualified[0].option.name, "dbtalk:dbtalk");
        assert!(qualified[0].option.id.starts_with("skill-"));
        assert!(!qualified[0].option.id.contains(':'));
        assert!(crate::inline_skills::is_valid_capability_id(
            &qualified[0].option.id
        ));
    }

    #[tokio::test]
    async fn apply_codex_proxy_and_find_session_propagate_errors_instead_of_swallowing() {
        let dir = tempfile::tempdir().unwrap();
        let missing_bin = dir
            .path()
            .join("nonexistent-codex-binary-for-error-propagation")
            .to_string_lossy()
            .to_string();
        let prefs_fn: PreferencesSnapshotFn = Arc::new(move || StoredPreferences {
            agents: Some(conflua_domain::preferences::StoredAgentsPreferences {
                codex: Some(conflua_domain::preferences::AgentPreferences {
                    path: Some(missing_bin.clone()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
        let mgr = RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
            prefs_fn,
        );

        // A5-P0-2: apply_codex_proxy must NOT swallow rebuild/verify failures.
        let proxy_err = mgr.apply_codex_proxy().await.unwrap_err();
        assert!(
            !proxy_err.to_string().is_empty(),
            "expected non-empty error from apply_codex_proxy"
        );

        // P1-03: find_session with no runtime hint must propagate runtime failure when
        // no other runtime finds the session (instead of returning Ok(None) because Claude/ACP succeeded).
        let find_err = mgr
            .find_session("01960000-0000-7000-8000-000000000099", None)
            .await
            .unwrap_err();
        assert!(
            !find_err.to_string().is_empty(),
            "expected find_session to propagate primary runtime error"
        );

        // P1-05: rename_session on a known non-Codex runtime must fail with Configuration error.
        mgr.remember_session_runtime(
            "01960000-0000-7000-8000-000000000088",
            RuntimeKind::Antigravity,
        );
        let rename_err = mgr
            .rename_session("01960000-0000-7000-8000-000000000088", "new name")
            .await
            .unwrap_err();
        assert!(
            matches!(rename_err, RuntimeError::Configuration { .. }),
            "expected Configuration error for non-Codex rename, got {rename_err:?}"
        );

        mgr.shutdown().await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn codex_queue_delete_live_skills_merge_and_mcp_cursor_loop_guard() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let codex_stub = dir.path().join("stub-codex-hooks.py");
        fs::write(
            &codex_stub,
            r#"#!/usr/bin/env python3
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"serverInfo": {"name": "stub"}}})
    elif method == "initialized":
        continue
    elif method == "thread/queue/delete":
        sub_id = params.get("queuedSubmissionId")
        send({"jsonrpc": "2.0", "id": req_id, "result": {"deleted": sub_id == "qs-ok"}})
    elif method == "skills/list":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"data": [{
            "cwd": params.get("cwds", [""])[0],
            "skills": [{
                "name": "live-skill",
                "description": "from live codex rpc",
                "scope": "repo",
                "enabled": True,
                "path": "/tmp/live-skill/SKILL.md"
            }]
        }]}})
    elif method == "mcpServerStatus/list":
        # Deliberately return a repeating cursor with distinct servers to verify cursor-loop guard
        idx = 2 if params.get("cursor") else 1
        send({"jsonrpc": "2.0", "id": req_id, "result": {
            "data": [{"name": f"srv-{idx}", "authStatus": "authenticated"}],
            "nextCursor": "loop-cursor"
        }})
    elif method == "thread/loaded/list":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"data": ["01960000-0000-7000-8000-000000000011"]}})
    elif method == "thread/start":
        send({"jsonrpc": "2.0", "id": req_id, "result": {
            "thread": {
                "id": "01960000-0000-7000-8000-000000000099",
                "name": "Managed Codex",
                "modelProvider": "openai",
                "cwd": params.get("cwd", "/tmp"),
                "status": {"type": "idle"}
            }
        }})
    elif method == "thread/archive":
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
    elif method == "thread/list":
        data = [{"id": "01960000-0000-7000-8000-000000000099", "archived": True}] if params.get("archived") else []
        send({"jsonrpc": "2.0", "id": req_id, "result": {"data": data, "nextCursor": None}})
    elif req_id is not None:
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
"#,
        )
        .unwrap();
        let mut perms = fs::metadata(&codex_stub).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&codex_stub, perms).unwrap();

        let codex_path = codex_stub.to_string_lossy().to_string();
        let prefs_fn: PreferencesSnapshotFn = Arc::new(move || StoredPreferences {
            agents: Some(conflua_domain::preferences::StoredAgentsPreferences {
                codex: Some(conflua_domain::preferences::AgentPreferences {
                    path: Some(codex_path.clone()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
        let mgr = RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
            prefs_fn,
        );

        // A4-P1-6: delete_codex_queued_submission
        assert!(mgr
            .codex_delete_queued_submission("01960000-0000-7000-8000-000000000011", "qs-ok")
            .await
            .unwrap());
        assert!(!mgr
            .codex_delete_queued_submission("01960000-0000-7000-8000-000000000011", "qs-miss")
            .await
            .unwrap());

        // A1-P1-8: live Codex skills/list merges cleanly
        let ws = dir.path().join("ws");
        fs::create_dir_all(&ws).unwrap();
        let skills = mgr
            .list_channel_skills_for_runtimes_async(
                &ws.to_string_lossy(),
                &[RuntimeKind::Codex],
                true,
            )
            .await;
        assert!(
            skills.iter().any(|s| s.name == "live-skill"),
            "expected live-skill from Codex RPC in {skills:?}"
        );

        // P2-08: MCP server pagination must break cleanly when cursor repeats
        let mcp_err = mgr
            .list_mcp_servers("01960000-0000-7000-8000-000000000011")
            .await
            .unwrap_err();
        assert!(
            mcp_err.to_string().contains("cursor") || mcp_err.to_string().contains("分页"),
            "expected cursor loop error, got {mcp_err:?}"
        );

        // A1-P0-3: connected_sessions reports loaded Codex threads
        let sid = "01960000-0000-7000-8000-000000000011".to_string();
        let connected = mgr
            .connected_sessions(std::slice::from_ref(&sid))
            .await
            .unwrap();
        assert!(
            connected.contains(&sid),
            "expected loaded Codex thread in connected_sessions: {connected:?}"
        );

        // External collision guard regression: managed Codex threads created/subscribed via
        // Conflua must appear in active_managed_session_ids() and clear on close_session().
        let created = mgr
            .create_session(RuntimeKind::Codex, &ws.to_string_lossy(), None, None)
            .await
            .unwrap();
        assert!(
            mgr.active_managed_session_ids()
                .iter()
                .any(|id| id.eq_ignore_ascii_case(&created.id)),
            "expected managed Codex session {} in active_managed_session_ids()",
            created.id
        );
        mgr.close_session(&created.id).await.unwrap();
        assert!(
            !mgr.active_managed_session_ids()
                .iter()
                .any(|id| id.eq_ignore_ascii_case(&created.id)),
            "closed Codex session {} must be removed from active_managed_session_ids()",
            created.id
        );

        mgr.shutdown().await;
    }

    #[tokio::test]
    async fn channel_skills_async_caches_within_ttl_and_bypasses_on_force_reload() {
        let dir = tempdir().unwrap();
        let ws = dir.path().join("ws");
        fs::create_dir_all(&ws).unwrap();
        write_skill(&ws, ".agents/skills", "skill-alpha", "first");

        let prefs_fn: PreferencesSnapshotFn = Arc::new(StoredPreferences::default);
        let mgr = RuntimeManager::new(
            RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
            prefs_fn,
        );
        let ws_str = ws.to_string_lossy().to_string();

        let first = mgr
            .list_channel_skills_for_runtimes_async(&ws_str, &[], false)
            .await;
        assert!(first.iter().any(|s| s.name == "skill-alpha"));

        // Add a second skill on disk: cached call (force_reload=false) still serves TTL snapshot.
        write_skill(&ws, ".agents/skills", "skill-beta", "second");
        let cached = mgr
            .list_channel_skills_for_runtimes_async(&ws_str, &[], false)
            .await;
        assert!(
            !cached.iter().any(|s| s.name == "skill-beta"),
            "expected TTL cache hit before force_reload"
        );

        // force_reload=true bypasses cache and discovers the newly added skill.
        let reloaded = mgr
            .list_channel_skills_for_runtimes_async(&ws_str, &[], true)
            .await;
        assert!(
            reloaded.iter().any(|s| s.name == "skill-beta"),
            "expected force_reload=true to bypass skills TTL cache"
        );

        mgr.shutdown().await;
    }

    #[test]
    fn resolve_cli_executable_handles_cli_self_windows_macos_dev_and_fallback() {
        let dir = tempdir().unwrap();

        // 1. Direct conflua-cli executable keeps itself verbatim.
        let cli_unix = dir.path().join("bin").join("conflua-cli");
        assert_eq!(
            resolve_cli_executable(Some(&cli_unix)),
            cli_unix.display().to_string()
        );
        let cli_win = dir.path().join("bin").join("conflua-cli.exe");
        assert_eq!(
            resolve_cli_executable(Some(&cli_win)),
            cli_win.display().to_string()
        );

        // 2. Windows packaged layout & Cargo dev target/ dir resolve sibling conflua-cli[.exe].
        let win_dir = dir.path().join("install-win");
        fs::create_dir_all(&win_dir).unwrap();
        let win_gui = win_dir.join("conflua.exe");
        let win_cli = win_dir.join("conflua-cli.exe");
        fs::write(&win_gui, b"gui").unwrap();
        fs::write(&win_cli, b"cli").unwrap();
        assert_eq!(
            resolve_cli_executable(Some(&win_gui)),
            win_cli.display().to_string()
        );

        let dev_dir = dir.path().join("target").join("debug");
        fs::create_dir_all(&dev_dir).unwrap();
        let dev_gui = dev_dir.join("conflua");
        let dev_cli = dev_dir.join("conflua-cli");
        fs::write(&dev_gui, b"gui").unwrap();
        fs::write(&dev_cli, b"cli").unwrap();
        assert_eq!(
            resolve_cli_executable(Some(&dev_gui)),
            dev_cli.display().to_string()
        );

        // 3. macOS single-process .app resolves Contents/Resources/backend/conflua-cli.
        let app_contents = dir.path().join("Conflua.app").join("Contents");
        let mac_macos = app_contents.join("MacOS");
        let mac_backend = app_contents.join("Resources").join("backend");
        fs::create_dir_all(&mac_macos).unwrap();
        fs::create_dir_all(&mac_backend).unwrap();
        let mac_gui = mac_macos.join("conflua");
        let mac_cli = mac_backend.join("conflua-cli");
        fs::write(&mac_gui, b"gui").unwrap();
        fs::write(&mac_cli, b"cli").unwrap();
        assert_eq!(
            resolve_cli_executable(Some(&mac_gui)),
            mac_cli.display().to_string()
        );

        // 4. Missing sibling CLI falls back to "conflua" (never returns GUI or conflua-server).
        let isolated = dir.path().join("isolated");
        fs::create_dir_all(&isolated).unwrap();
        let solo_gui = isolated.join("conflua");
        let solo_server = isolated.join("conflua-server");
        fs::write(&solo_gui, b"gui").unwrap();
        fs::write(&solo_server, b"srv").unwrap();
        assert_eq!(resolve_cli_executable(Some(&solo_gui)), "conflua");
        assert_eq!(resolve_cli_executable(Some(&solo_server)), "conflua");
        assert_eq!(resolve_cli_executable(None), "conflua");

        let cfg = RuntimeManagerConfig::new_with_exe(
            "http://127.0.0.1:9081",
            dir.path().to_path_buf(),
            Some(&mac_gui),
        );
        assert_eq!(cfg.cli_executable, mac_cli.display().to_string());
    }
}
