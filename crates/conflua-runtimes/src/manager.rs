use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use conflua_domain::models::AgentRuntime;
use conflua_domain::preferences::StoredPreferences;
use serde_json::{json, Value};

use crate::acp::adapter::{AcpLaunchConfig, AcpRuntimeAdapter};
use crate::acp::antigravity::AntigravityDialect;
use crate::acp::grok::GrokDialect;
use crate::agent_setup::{
    AgentPrefEntry, AgentSetupPreferencesProvider, AgentSetupService,
    LocalAgentEnvironmentInspector, LocalAgentInstaller,
};
use crate::claude::{ClaudeRuntimeAdapter, ClaudeRuntimeConfig};
use crate::codex::{CodexAdapter, CodexConfig};
use crate::plugin_sync::{deduplicate_skills, discover_skills_in_dir, workspace_skills_dir};
use crate::terminal::{TerminalActivityEvent, TerminalHub, TerminalTurnStatus};
use crate::traits::{
    apply_allowed_models_to_catalog, filter_allowed_models, AgentRuntimeAdapter, CatalogIssue,
    DeliveryReceipt, DeliveryRequest, InterruptResult, McpServerOption, McpToolOption, ModelInfo,
    RuntimeError, RuntimeKind, RuntimeResult, SessionInfo, SessionModelCatalog, SessionModelOption,
    SessionStatus, SkillOption,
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
    agent_setup: AgentSetupService,
    adapters: Mutex<Option<CachedAdapters>>,
    session_runtimes: Mutex<HashMap<String, RuntimeKind>>,
}

impl RuntimeManager {
    pub fn new(config: RuntimeManagerConfig, prefs_fn: PreferencesSnapshotFn) -> Self {
        let setup_prefs = Arc::new(ClosureSetupPrefs(Arc::clone(&prefs_fn)));
        let inspector = Arc::new(LocalAgentEnvironmentInspector::default());
        let installer = Arc::new(LocalAgentInstaller::default());
        let agent_setup = AgentSetupService::new(setup_prefs, inspector, installer);
        Self {
            config,
            prefs_fn,
            terminal_hub: TerminalHub::default(),
            agent_setup,
            adapters: Mutex::new(None),
            session_runtimes: Mutex::new(HashMap::new()),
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
        let hub = self.terminal_hub.clone();
        let handler = Arc::new(move |method: &str, params: &Value| {
            let sid = params
                .get("threadId")
                .or_else(|| params.get("sessionId"))
                .and_then(Value::as_str)
                .unwrap_or("codex");
            let text = params
                .get("delta")
                .or_else(|| params.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !text.is_empty() {
                let _ = hub.append_event(
                    sid,
                    TerminalActivityEvent::AssistantDelta {
                        seq: 0,
                        ts: String::new(),
                        turn_id: method.to_string(),
                        item_id: method.to_string(),
                        delta: text.to_string(),
                    },
                );
            }
        });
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
            .with_notification_handler(handler),
        )
    }

    fn build_agy(
        &self,
        path: &str,
        perm: &str,
        proxy: &str,
    ) -> Arc<AcpRuntimeAdapter<AntigravityDialect>> {
        let hub = self.terminal_hub.clone();
        let handler = Arc::new(move |method: &str, params: &Value| {
            if let Some(sid) = params.get("sessionId").and_then(Value::as_str) {
                let delta = params
                    .get("update")
                    .and_then(|u| u.get("content"))
                    .and_then(|c| c.get("text"))
                    .and_then(Value::as_str)
                    .or_else(|| params.get("text").and_then(Value::as_str))
                    .unwrap_or("");
                if !delta.is_empty() {
                    let _ = hub.append_event(
                        sid,
                        TerminalActivityEvent::AssistantDelta {
                            seq: 0,
                            ts: String::new(),
                            turn_id: method.to_string(),
                            item_id: method.to_string(),
                            delta: delta.to_string(),
                        },
                    );
                }
            }
        });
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
            .with_notification_handler(handler),
        )
    }

    fn build_grok(
        &self,
        path: &str,
        perm: &str,
        proxy: &str,
    ) -> Arc<AcpRuntimeAdapter<GrokDialect>> {
        let hub = self.terminal_hub.clone();
        let handler = Arc::new(move |method: &str, params: &Value| {
            if let Some(sid) = params.get("sessionId").and_then(Value::as_str) {
                let delta = params
                    .get("update")
                    .and_then(|u| u.get("content"))
                    .and_then(|c| c.get("text"))
                    .and_then(Value::as_str)
                    .or_else(|| params.get("text").and_then(Value::as_str))
                    .unwrap_or("");
                if !delta.is_empty() {
                    let _ = hub.append_event(
                        sid,
                        TerminalActivityEvent::AssistantDelta {
                            seq: 0,
                            ts: String::new(),
                            turn_id: method.to_string(),
                            item_id: method.to_string(),
                            delta: delta.to_string(),
                        },
                    );
                }
            }
        });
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
            .with_notification_handler(handler),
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

    pub fn runtime_for_session(&self, session_id: &str) -> RuntimeKind {
        if let Ok(map) = self.session_runtimes.lock() {
            if let Some(kind) = map.get(session_id) {
                return *kind;
            }
        }
        // Default heuristic when runtime wasn't registered yet.
        RuntimeKind::Codex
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
                let sid = crate::agent_setup::types::new_uuid_v4().to_string();
                let mut s = cached.codex.resume_thread(&sid, working_path).await?;
                if s.id.is_empty() {
                    s.id = sid;
                }
                s
            }
            RuntimeKind::Antigravity => {
                let sid = crate::agent_setup::types::new_uuid_v4().to_string();
                let st = cached.agy.open_session(&sid, working_path).await?;
                SessionInfo {
                    id: sid.clone(),
                    runtime: RuntimeKind::Antigravity,
                    provider: "antigravity".into(),
                    name: sid,
                    status: SessionStatus::Idle,
                    archived: false,
                    model: st.current_model_id,
                    reasoning_effort: st.current_reasoning_effort,
                    cwd: Some(working_path.to_string()),
                    updated_at: None,
                    extra: Value::Null,
                }
            }
            RuntimeKind::Grok => {
                let sid = crate::agent_setup::types::new_uuid_v4().to_string();
                let st = cached.grok.open_session(&sid, working_path).await?;
                SessionInfo {
                    id: sid.clone(),
                    runtime: RuntimeKind::Grok,
                    provider: "grok".into(),
                    name: sid,
                    status: SessionStatus::Idle,
                    archived: false,
                    model: st.current_model_id,
                    reasoning_effort: st.current_reasoning_effort,
                    cwd: Some(working_path.to_string()),
                    updated_at: None,
                    extra: Value::Null,
                }
            }
        };
        self.remember_session_runtime(&info.id, kind);
        Ok(info)
    }

    pub async fn deliver(&self, request: &DeliveryRequest) -> RuntimeResult<DeliveryReceipt> {
        let kind = self.runtime_for_session(&request.target_session_id);
        let cached = self.snapshot_adapters();

        let _ = self.terminal_hub.append_event(
            &request.target_session_id,
            TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: String::new(),
                turn_id: request.delivery_id.clone(),
                prompt: Some(request.render_text()),
                has_images: Some(false),
            },
        );

        let result = match kind {
            RuntimeKind::Codex => cached.codex.deliver(request).await,
            RuntimeKind::Antigravity => cached.agy.deliver(request).await,
            RuntimeKind::Grok => cached.grok.deliver(request).await,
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
                let (turn_id, _done_rx) = worker
                    .submit(vec![
                        json!({ "type": "text", "text": request.render_text() }),
                    ])
                    .await
                    .map_err(|e| RuntimeError::DeliveryRejected {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                Ok(DeliveryReceipt {
                    submission_id: turn_id,
                    method: crate::traits::SubmissionMethod::Prompt,
                    raw: Value::Null,
                })
            }
        };

        let (status, error) = match &result {
            Ok(_) => (TerminalTurnStatus::Completed, None),
            Err(err) => (TerminalTurnStatus::Failed, Some(err.to_string())),
        };
        let _ = self.terminal_hub.append_event(
            &request.target_session_id,
            TerminalActivityEvent::TurnFinished {
                seq: 0,
                ts: String::new(),
                turn_id: request.delivery_id.clone(),
                status,
                error,
                duration_ms: None,
            },
        );
        result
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
            }
        }
        Ok(())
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
        let ws = std::path::Path::new(workspace_path);
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        let mut all = Vec::new();
        all.extend(discover_skills_in_dir(
            &ws.join(".agents").join("skills"),
            "repo",
            "repo",
            None,
        ));
        for kind in [
            RuntimeKind::Codex,
            RuntimeKind::Antigravity,
            RuntimeKind::Grok,
            RuntimeKind::Claude,
        ] {
            let repo_dir = workspace_skills_dir(ws, kind);
            all.extend(discover_skills_in_dir(&repo_dir, "repo", "repo", None));
            if let Some(ref h) = home {
                let global_dir = workspace_skills_dir(h, kind);
                all.extend(discover_skills_in_dir(&global_dir, "user", "user", None));
            }
        }
        if let Some(ref h) = home {
            all.extend(discover_skills_in_dir(
                &h.join(".agents").join("skills"),
                "user",
                "user",
                None,
            ));
            for plugin_root in [
                h.join(".gemini").join("config").join("plugins"),
                h.join(".claude").join("plugins"),
            ] {
                if let Ok(entries) = std::fs::read_dir(&plugin_root) {
                    for entry in entries.flatten() {
                        let plugin_path = entry.path();
                        let skills_dir = plugin_path.join("skills");
                        if skills_dir.is_dir() {
                            let pid = entry.file_name().to_string_lossy().to_string();
                            all.extend(discover_skills_in_dir(
                                &skills_dir,
                                "user",
                                "plugin",
                                Some(&pid),
                            ));
                        }
                    }
                }
            }
        }
        deduplicate_skills(all)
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
