use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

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
use crate::claude::{ClaudeRuntimeAdapter, ClaudeRuntimeConfig};
use crate::codex::{
    CodexAdapter, CodexConfig, CodexInputPage, CodexQueueHead, CodexQueuePage, CodexTerminalBridge,
};
use crate::inline_skills::make_local_skill_id;
use crate::plugin_sync::{
    deduplicate_skills, discover_skills_in_dir, is_newer, resolve_bundled_plugin_dir,
    workspace_skills_dir, DiscoveredSkill,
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

impl RuntimeManagerConfig {
    pub fn new(conflua_url: impl Into<String>, user_root: PathBuf) -> Self {
        let cli_executable = std::env::current_exe()
            .ok()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "conflua-cli".to_string());
        Self {
            conflua_url: conflua_url.into(),
            cli_executable,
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
    activity_cb: Arc<RwLock<Option<SessionActivityCallback>>>,
}

impl RuntimeManager {
    pub fn new(config: RuntimeManagerConfig, prefs_fn: PreferencesSnapshotFn) -> Self {
        let setup_prefs = Arc::new(ClosureSetupPrefs(Arc::clone(&prefs_fn)));
        let inspector = Arc::new(LocalAgentEnvironmentInspector::default());
        let installer = Arc::new(LocalAgentInstaller::default());
        let agent_setup = AgentSetupService::new(setup_prefs, inspector, installer);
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

    fn resolve_agent_settings(&self, kind: RuntimeKind) -> (String, String, String) {
        let prefs = (self.prefs_fn)();
        let agents = prefs.agents.unwrap_or_default();
        let (entry, default_cmd) = match kind {
            RuntimeKind::Codex => (agents.codex, "codex"),
            RuntimeKind::Antigravity => (agents.antigravity, "agy"),
            RuntimeKind::Grok => (agents.grok, "grok"),
            RuntimeKind::Claude => (agents.claude, "claude"),
        };
        let path = entry
            .as_ref()
            .and_then(|e| e.path.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_cmd)
            .to_string();
        let permission = entry
            .as_ref()
            .and_then(|e| e.permission.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("full-access")
            .to_string();
        let proxy = entry
            .as_ref()
            .and_then(|e| e.https_proxy.as_deref())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        (path, permission, proxy)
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
            .with_notification_handler(self.codex_terminal_bridge.notification_handler()),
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
            .with_activity_callback(self.forwarding_activity_callback()),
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
            .with_activity_callback(self.forwarding_activity_callback()),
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
        let adapter = Arc::new(ClaudeRuntimeAdapter::new(
            self.config.conflua_url.clone(),
            cfg,
            None,
        ));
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
        let codex_key = self.resolve_agent_settings(RuntimeKind::Codex);
        let agy_key = self.resolve_agent_settings(RuntimeKind::Antigravity);
        let grok_key = self.resolve_agent_settings(RuntimeKind::Grok);
        let claude_key = self.resolve_agent_settings(RuntimeKind::Claude);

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

    pub fn runtime_for_session(&self, session_id: &str) -> RuntimeKind {
        if let Ok(map) = self.session_runtimes.lock() {
            if let Some(kind) = map.get(session_id) {
                return *kind;
            }
            if let Some((_, kind)) = map
                .iter()
                .find(|(k, _)| Self::same_session_id(k, session_id))
            {
                return *kind;
            }
        }
        // Default heuristic when runtime wasn't registered yet.
        RuntimeKind::Codex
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
                let (live_status, _) = cached.agy.session_presence(session_id);
                if live_status != SessionStatus::Unavailable {
                    let open_state = cached.agy.open_session(session_id, "").await.ok();
                    if let Ok(sessions) = cached.agy.list_sessions(None).await {
                        if let Some(mut found) = sessions
                            .into_iter()
                            .find(|s| Self::same_session_id(&s.id, session_id))
                        {
                            found.status = live_status;
                            if found.model.is_none() {
                                found.model =
                                    open_state.as_ref().and_then(|s| s.current_model_id.clone());
                            }
                            if found.reasoning_effort.is_none() {
                                found.reasoning_effort = open_state
                                    .as_ref()
                                    .and_then(|s| s.current_reasoning_effort.clone());
                            }
                            return Ok(Some(found));
                        }
                    }
                    return Ok(Some(SessionInfo {
                        id: session_id.to_string(),
                        runtime: RuntimeKind::Antigravity,
                        provider: "antigravity".into(),
                        name: session_id.to_string(),
                        status: live_status,
                        archived: false,
                        model: open_state.as_ref().and_then(|s| s.current_model_id.clone()),
                        reasoning_effort: open_state
                            .as_ref()
                            .and_then(|s| s.current_reasoning_effort.clone()),
                        cwd: None,
                        updated_at: None,
                        extra: Value::Null,
                    }));
                }
                let sessions = cached.agy.list_sessions(None).await?;
                Ok(sessions
                    .into_iter()
                    .find(|s| Self::same_session_id(&s.id, session_id)))
            }
            RuntimeKind::Grok => {
                let (live_status, _) = cached.grok.session_presence(session_id);
                if live_status != SessionStatus::Unavailable {
                    let open_state = cached.grok.open_session(session_id, "").await.ok();
                    if let Ok(sessions) = cached.grok.list_sessions(None).await {
                        if let Some(mut found) = sessions
                            .into_iter()
                            .find(|s| Self::same_session_id(&s.id, session_id))
                        {
                            found.status = live_status;
                            if found.model.is_none() {
                                found.model =
                                    open_state.as_ref().and_then(|s| s.current_model_id.clone());
                            }
                            if found.reasoning_effort.is_none() {
                                found.reasoning_effort = open_state
                                    .as_ref()
                                    .and_then(|s| s.current_reasoning_effort.clone());
                            }
                            return Ok(Some(found));
                        }
                    }
                    return Ok(Some(SessionInfo {
                        id: session_id.to_string(),
                        runtime: RuntimeKind::Grok,
                        provider: "grok".into(),
                        name: session_id.to_string(),
                        status: live_status,
                        archived: false,
                        model: open_state.as_ref().and_then(|s| s.current_model_id.clone()),
                        reasoning_effort: open_state
                            .as_ref()
                            .and_then(|s| s.current_reasoning_effort.clone()),
                        cwd: None,
                        updated_at: None,
                        extra: Value::Null,
                    }));
                }
                let sessions = cached.grok.list_sessions(None).await?;
                Ok(sessions
                    .into_iter()
                    .find(|s| Self::same_session_id(&s.id, session_id)))
            }
            RuntimeKind::Claude => Ok(cached.claude.find_session(session_id).map(|c| {
                let extra = if c.status == "offline" {
                    json!({ "status": "offline" })
                } else {
                    Value::Null
                };
                SessionInfo {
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
                        "error" => SessionStatus::Error,
                        _ => SessionStatus::Unavailable,
                    },
                    archived: false,
                    model: c.model,
                    reasoning_effort: c.reasoning_effort,
                    cwd: c.cwd,
                    updated_at: None,
                    extra,
                }
            })),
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

        let mut any_succeeded = false;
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
                Ok(None) => {
                    any_succeeded = true;
                }
                Err(err) => {
                    last_error = Some(err);
                }
            }
        }

        if !any_succeeded {
            if let Some(err) = last_error {
                return Err(err);
            }
        }
        Ok(None)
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
                .list_sessions(cwd)
                .into_iter()
                .map(|c| SessionInfo {
                    id: c.id,
                    runtime: RuntimeKind::Claude,
                    provider: "claude".into(),
                    name: c.name,
                    status: match c.status.as_str() {
                        "active" | "busy" => SessionStatus::Active,
                        "idle" => SessionStatus::Idle,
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
        let options: Vec<SessionModelOption> = self
            .list_models(kind, None)
            .await?
            .into_iter()
            .map(SessionModelOption::from)
            .collect();
        if include_all {
            Ok(options)
        } else {
            Ok(filter_allowed_models(&options, &self.allowed_models(kind)))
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
        self.remember_session_runtime(session_id, kind);
        let cached = self.snapshot_adapters();
        let catalog = match kind {
            RuntimeKind::Antigravity => {
                let (current_model, current_effort, models) =
                    cached.agy.session_model_state(session_id, cwd).await?;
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
                let (current_model, current_effort, models) =
                    cached.grok.session_model_state(session_id, cwd).await?;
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
                let thread_info = cached.codex.read_thread(session_id).await.ok();
                let provider = thread_info
                    .as_ref()
                    .map(|t| t.provider.clone())
                    .or_else(|| {
                        stored_provider
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(ToOwned::to_owned)
                    })
                    .unwrap_or_else(|| "openai".to_string());
                let mut models = cached
                    .codex
                    .list_models_for_provider(Some(&provider))
                    .await?;
                if models.is_empty() {
                    models = cached.codex.list_models_for_provider(None).await?;
                }
                let current_model = thread_info
                    .as_ref()
                    .and_then(|t| t.model.clone())
                    .or_else(|| stored_model.map(ToOwned::to_owned));
                let current_effort = thread_info
                    .as_ref()
                    .and_then(|t| t.reasoning_effort.clone());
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
                    .model_catalog_with_cwd(session_id, cwd)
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
                        })
                        .collect(),
                }
            }
        };
        Ok(apply_allowed_models_to_catalog(
            catalog,
            &self.allowed_models(kind),
        ))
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
                    .map_err(|e| RuntimeError::Disconnected {
                        runtime: "claude".into(),
                        message: e.to_string(),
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
                        })
                        .collect(),
                }
            }
        };
        Ok(apply_allowed_models_to_catalog(
            catalog,
            &self.allowed_models(kind),
        ))
    }

    pub async fn create_session(
        &self,
        kind: RuntimeKind,
        working_path: &str,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> RuntimeResult<SessionInfo> {
        let cached = self.snapshot_adapters();
        let info = match kind {
            RuntimeKind::Claude => {
                let created = cached
                    .claude
                    .create_session(
                        working_path,
                        model.unwrap_or("claude-sonnet-4-5").to_string(),
                        effort.map(ToOwned::to_owned),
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
                    reasoning_effort: effort.map(ToOwned::to_owned),
                    cwd: created.cwd,
                    updated_at: None,
                    extra: Value::Null,
                }
            }
            RuntimeKind::Codex => {
                cached
                    .codex
                    .create_session(working_path, model, effort)
                    .await?
            }
            RuntimeKind::Antigravity => {
                cached
                    .agy
                    .create_session(working_path, model, effort)
                    .await?
            }
            RuntimeKind::Grok => {
                cached
                    .grok
                    .create_session(working_path, model, effort)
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
                        None,
                    )
                    .await
                    .map_err(|e| RuntimeError::SessionUnavailable {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                let mut blocks = vec![json!({ "type": "text", "text": request.render_text() })];
                for image in &request.images {
                    if let Some(encoded) = crate::traits::read_image_base64(&image.path) {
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
                let r = cached.claude.interrupt(session_id).await.map_err(|e| {
                    RuntimeError::Disconnected {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    }
                })?;
                Ok(InterruptResult {
                    session_id: session_id.to_string(),
                    interrupted: r.status != "not_running",
                    detail: r.turn_id,
                })
            }
        }
    }

    pub async fn resume_session(&self, session_id: &str, cwd: &str) -> RuntimeResult<SessionInfo> {
        let kind = self.runtime_for_session(session_id);
        let cached = self.snapshot_adapters();
        match kind {
            RuntimeKind::Codex => cached.codex.resume_thread(session_id, cwd).await,
            RuntimeKind::Antigravity => {
                let st = cached.agy.open_session(session_id, cwd).await?;
                Ok(SessionInfo {
                    id: session_id.to_string(),
                    runtime: RuntimeKind::Antigravity,
                    provider: "antigravity".into(),
                    name: session_id.to_string(),
                    status: SessionStatus::Idle,
                    archived: false,
                    model: st.current_model_id,
                    reasoning_effort: st.current_reasoning_effort,
                    cwd: Some(cwd.to_string()),
                    updated_at: None,
                    extra: Value::Null,
                })
            }
            RuntimeKind::Grok => {
                let st = cached.grok.open_session(session_id, cwd).await?;
                Ok(SessionInfo {
                    id: session_id.to_string(),
                    runtime: RuntimeKind::Grok,
                    provider: "grok".into(),
                    name: session_id.to_string(),
                    status: SessionStatus::Idle,
                    archived: false,
                    model: st.current_model_id,
                    reasoning_effort: st.current_reasoning_effort,
                    cwd: Some(cwd.to_string()),
                    updated_at: None,
                    extra: Value::Null,
                })
            }
            RuntimeKind::Claude => {
                let info = cached
                    .claude
                    .resume_session(session_id, Some(cwd))
                    .await
                    .map_err(|e| RuntimeError::SessionUnavailable {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                Ok(SessionInfo {
                    id: info.id,
                    runtime: RuntimeKind::Claude,
                    provider: "claude".into(),
                    name: info.name,
                    status: SessionStatus::Idle,
                    archived: false,
                    model: info.model,
                    reasoning_effort: None,
                    cwd: info.cwd,
                    updated_at: None,
                    extra: Value::Null,
                })
            }
        }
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
                cached.claude.close_session(session_id);
                self.notify_activity(session_id);
            }
        }
        Ok(())
    }

    pub async fn rename_session(&self, session_id: &str, name: &str) -> RuntimeResult<SessionInfo> {
        let cached = self.snapshot_adapters();
        cached.codex.rename_session(session_id, name).await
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
        _force_reload: bool,
    ) -> Vec<SkillOption> {
        let mut targets: Vec<RuntimeKind> = Vec::new();
        for &rt in runtimes {
            if !targets.contains(&rt) {
                targets.push(rt);
            }
        }
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        discover_channel_skills_with_home(workspace_path, &targets, home.as_deref())
    }

    pub async fn apply_codex_proxy(&self) -> RuntimeResult<()> {
        let (_, _, proxy) = self.resolve_agent_settings(RuntimeKind::Codex);
        let cached = self.snapshot_adapters();
        let _ = cached
            .codex
            .write_config("network.httpsProxy", Value::String(proxy))
            .await;
        Ok(())
    }

    /// Gracefully tear down all hosted runtime child processes and terminal hub streams.
    pub async fn shutdown(&self) {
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
}
