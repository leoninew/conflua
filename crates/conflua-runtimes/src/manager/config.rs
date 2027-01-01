use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use conflua_domain::preferences::StoredPreferences;

use crate::acp::adapter::{AcpLaunchConfig, AcpRuntimeAdapter};
use crate::acp::antigravity::AntigravityDialect;
use crate::acp::grok::GrokDialect;
use crate::acp::AcpEventNormalizer;
use crate::agent_setup::{AgentSetupService, LocalAgentEnvironmentInspector, LocalAgentInstaller};
use crate::claude::{ClaudeRuntimeAdapter, ClaudeRuntimeConfig};
use crate::codex::{CodexAdapter, CodexConfig, CodexTerminalBridge};
use crate::terminal::TerminalHub;
use crate::traits::{RuntimeError, RuntimeKind, SessionActivityCallback, SessionModelOption};

use super::*;

impl RuntimeManager {
    pub fn new(config: RuntimeManagerConfig, prefs_fn: PreferencesSnapshotFn) -> Self {
        crate::shell_env::prewarm_hydrated_env();
        let setup_prefs = Arc::new(ClosureSetupPrefs(Arc::clone(&prefs_fn)));
        let inspector = Arc::new(LocalAgentEnvironmentInspector::default());
        let installer = Arc::new(LocalAgentInstaller::default());
        let sync_cfg = config.clone();
        let sync_prefs = Arc::clone(&prefs_fn);
        let agent_setup = AgentSetupService::new(setup_prefs, inspector, installer)
            .with_on_install_succeeded(Arc::new(move |runtime| {
                sync_bundled_plugin_for_runtime(runtime, &sync_cfg, &sync_prefs)
            }));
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
            session_prompt_modes: Mutex::new(HashMap::new()),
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

    pub(super) fn forwarding_activity_callback(&self) -> SessionActivityCallback {
        let slot = Arc::clone(&self.activity_cb);
        Arc::new(move |session_id: &str| {
            let cb = slot.read().ok().and_then(|g| g.clone());
            if let Some(callback) = cb {
                callback(session_id);
            }
        })
    }

    pub(super) fn notify_activity(&self, session_id: &str) {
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

    /// Spawn background bundled plugin synchronization for all four hosts (`codex`, `agy`, `claude`, `grok`).
    pub fn start_bundled_plugin_sync(&self) -> bool {
        self.start_bundled_plugin_sync_with_timeouts(
            self.config.plugin_sync_host_timeout,
            self.config.plugin_sync_command_timeout,
        )
    }

    /// Same as [`Self::start_bundled_plugin_sync`] with explicit per-host and per-command timeouts.
    pub fn start_bundled_plugin_sync_with_timeouts(
        &self,
        host_timeout: Duration,
        command_timeout: Duration,
    ) -> bool {
        let Some(sync_cfg) =
            build_plugin_sync_config(&self.config, &self.prefs_fn, host_timeout, command_timeout)
        else {
            tracing::debug!(
                "Skipping Conflua plugin synchronization; bundled plugin resources not found"
            );
            return false;
        };
        start_plugin_sync(sync_cfg)
    }

    pub(super) fn resolve_agent_settings_from_prefs(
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

    pub(super) fn resolve_agent_settings(&self, kind: RuntimeKind) -> (String, String, String) {
        let prefs = (self.prefs_fn)();
        Self::resolve_agent_settings_from_prefs(&prefs, kind)
    }

    pub(super) fn codex_command(path: &str) -> Vec<String> {
        vec![
            path.to_string(),
            "app-server".into(),
            "--listen".into(),
            "stdio://".into(),
        ]
    }

    pub(super) fn agy_command(path: &str) -> Vec<String> {
        vec![path.to_string(), "acp".into(), "--stdio".into()]
    }

    pub(super) fn grok_command(path: &str) -> Vec<String> {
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

    pub(super) fn effort_resolver_for(
        &self,
        kind: RuntimeKind,
    ) -> crate::traits::ModelEffortResolver {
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

    pub(super) fn decorate_model_options(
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

    pub(super) fn build_codex(&self, path: &str, perm: &str, proxy: &str) -> Arc<CodexAdapter> {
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
            .with_close_handler(self.codex_terminal_bridge.close_handler())
            .with_effort_resolver(self.effort_resolver_for(RuntimeKind::Codex)),
        )
    }

    pub(super) fn build_agy(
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

    pub(super) fn build_grok(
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

    pub(super) fn build_claude(
        &self,
        path: &str,
        perm: &str,
        proxy: &str,
    ) -> Arc<ClaudeRuntimeAdapter> {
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

    pub(super) fn snapshot_adapters(&self) -> CachedAdapters {
        let prefs = (self.prefs_fn)();
        let codex_key = Self::resolve_agent_settings_from_prefs(&prefs, RuntimeKind::Codex);
        let agy_key = Self::resolve_agent_settings_from_prefs(&prefs, RuntimeKind::Antigravity);
        let grok_key = Self::resolve_agent_settings_from_prefs(&prefs, RuntimeKind::Grok);
        let claude_key = Self::resolve_agent_settings_from_prefs(&prefs, RuntimeKind::Claude);

        let mut guard = self.adapters.lock().unwrap_or_else(|e| e.into_inner());
        let saved_modes: Vec<(String, PromptMode)> = self
            .session_prompt_modes
            .lock()
            .map(|map| map.iter().map(|(k, v)| (k.clone(), *v)).collect())
            .unwrap_or_default();
        if let Some(ref mut cached) = *guard {
            if cached.codex_key != codex_key {
                let rebuilt = self.build_codex(&codex_key.0, &codex_key.1, &codex_key.2);
                for (sid, mode) in &saved_modes {
                    rebuilt.remember_session_prompt_mode(sid, *mode);
                }
                cached.codex = rebuilt;
                cached.codex_key = codex_key;
            }
            if cached.agy_key != agy_key {
                let rebuilt = self.build_agy(&agy_key.0, &agy_key.1, &agy_key.2);
                for (sid, mode) in &saved_modes {
                    rebuilt.remember_session_prompt_mode(sid, *mode);
                }
                cached.agy = rebuilt;
                cached.agy_key = agy_key;
            }
            if cached.grok_key != grok_key {
                let rebuilt = self.build_grok(&grok_key.0, &grok_key.1, &grok_key.2);
                for (sid, mode) in &saved_modes {
                    rebuilt.remember_session_prompt_mode(sid, *mode);
                }
                cached.grok = rebuilt;
                cached.grok_key = grok_key;
            }
            if cached.claude_key != claude_key {
                let rebuilt = self.build_claude(&claude_key.0, &claude_key.1, &claude_key.2);
                for (sid, mode) in &saved_modes {
                    rebuilt.remember_session_prompt_mode(sid, *mode);
                }
                cached.claude = rebuilt;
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
        for (sid, mode) in &saved_modes {
            created.codex.remember_session_prompt_mode(sid, *mode);
            created.agy.remember_session_prompt_mode(sid, *mode);
            created.grok.remember_session_prompt_mode(sid, *mode);
            created.claude.remember_session_prompt_mode(sid, *mode);
        }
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

    pub fn remember_session_prompt_mode(&self, session_id: &str, mode: PromptMode) {
        if let Ok(mut map) = self.session_prompt_modes.lock() {
            map.insert(session_id.to_ascii_lowercase(), mode);
        }
        if let Ok(guard) = self.adapters.lock() {
            if let Some(ref cached) = *guard {
                cached.codex.remember_session_prompt_mode(session_id, mode);
                cached.agy.remember_session_prompt_mode(session_id, mode);
                cached.grok.remember_session_prompt_mode(session_id, mode);
                cached.claude.remember_session_prompt_mode(session_id, mode);
            }
        }
    }

    pub(super) fn explicit_prompt_mode_for_session(&self, session_id: &str) -> Option<PromptMode> {
        self.session_prompt_modes
            .lock()
            .ok()
            .and_then(|map| map.get(&session_id.to_ascii_lowercase()).copied())
    }

    pub(super) fn sync_prompt_mode_to_adapters(&self, cached: &CachedAdapters, session_id: &str) {
        if let Some(mode) = self.explicit_prompt_mode_for_session(session_id) {
            cached.codex.remember_session_prompt_mode(session_id, mode);
            cached.agy.remember_session_prompt_mode(session_id, mode);
            cached.grok.remember_session_prompt_mode(session_id, mode);
            cached.claude.remember_session_prompt_mode(session_id, mode);
        }
    }

    pub fn prompt_mode_for_session(&self, session_id: &str) -> PromptMode {
        self.session_prompt_modes
            .lock()
            .ok()
            .and_then(|map| map.get(&session_id.to_ascii_lowercase()).copied())
            .unwrap_or_default()
    }

    pub(super) fn same_session_id(left: &str, right: &str) -> bool {
        let l = left.trim();
        let r = right.trim();
        match (uuid::Uuid::parse_str(l), uuid::Uuid::parse_str(r)) {
            (Ok(a), Ok(b)) => a == b,
            _ => l.eq_ignore_ascii_case(r),
        }
    }

    pub(super) fn is_codex_session_missing_error(err: &RuntimeError) -> bool {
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
}
