use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use super::errors::ClaudeError;
use super::session::{
    ActivityCallback, ClaudeInterruptResult, ClaudeMcpServerOption, ClaudeModelCatalog,
    ClaudeModelOption, ClaudeRuntimeConfig, ManagedClaudeSession, TerminalCallback,
};
use super::sessions_store::{ClaudeSessionInfo, ClaudeSessionStore};
use crate::traits::{PromptMode, SessionCreateOptions};

const CLAUDE_MODEL_CACHE_TTL: Duration = Duration::from_secs(300);

/// High-level manager for native Claude Code sessions and local transcript store.
pub struct ClaudeRuntimeAdapter {
    conflua_url: String,
    config: ClaudeRuntimeConfig,
    config_dir: Option<PathBuf>,
    workers: Mutex<HashMap<String, Arc<ManagedClaudeSession>>>,
    session_prompt_modes: Mutex<HashMap<String, PromptMode>>,
    model_cache: Mutex<Option<(Instant, Vec<ClaudeModelOption>)>>,
    model_refresh_lock: AsyncMutex<()>,
    activity_cb: Mutex<Option<ActivityCallback>>,
    terminal_cb: Mutex<Option<TerminalCallback>>,
    effort_resolver: Option<crate::traits::ModelEffortResolver>,
}

impl ClaudeRuntimeAdapter {
    pub fn new(
        conflua_url: impl Into<String>,
        config: ClaudeRuntimeConfig,
        config_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            conflua_url: conflua_url.into(),
            config,
            config_dir,
            workers: Mutex::new(HashMap::new()),
            session_prompt_modes: Mutex::new(HashMap::new()),
            model_cache: Mutex::new(None),
            model_refresh_lock: AsyncMutex::new(()),
            activity_cb: Mutex::new(None),
            terminal_cb: Mutex::new(None),
            effort_resolver: None,
        }
    }

    pub fn with_effort_resolver(mut self, resolver: crate::traits::ModelEffortResolver) -> Self {
        self.effort_resolver = Some(resolver);
        self
    }

    pub fn set_activity_callback(&self, cb: Option<ActivityCallback>) {
        if let Ok(mut guard) = self.activity_cb.lock() {
            *guard = cb;
        }
    }

    pub fn set_terminal_event_callback(&self, cb: Option<TerminalCallback>) {
        if let Ok(mut guard) = self.terminal_cb.lock() {
            *guard = cb;
        }
    }

    pub fn store(&self) -> ClaudeSessionStore {
        let base = self.config_dir.clone().unwrap_or_else(|| {
            let home = std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            home.join(".claude")
        });
        ClaudeSessionStore::new(base.join("projects"))
    }

    fn effective_activity_cb(&self) -> ActivityCallback {
        self.activity_cb
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| Arc::new(|_| {}))
    }

    fn effective_terminal_cb(&self) -> TerminalCallback {
        self.terminal_cb
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| Arc::new(|_, _, _| {}))
    }

    pub fn active_worker_session_ids(&self) -> Vec<String> {
        self.workers
            .lock()
            .map(|map| {
                map.iter()
                    .filter(|(_, w)| w.is_alive())
                    .map(|(k, _)| k.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn merge_live_workers(
        &self,
        mut by_id: HashMap<String, ClaudeSessionInfo>,
        cwd: Option<&str>,
    ) -> Vec<ClaudeSessionInfo> {
        let norm_target = cwd.map(|target_cwd| {
            Path::new(target_cwd)
                .canonicalize()
                .unwrap_or_else(|_| PathBuf::from(target_cwd))
        });
        let worker_snaps: Vec<(String, String, ClaudeSessionInfo)> = self
            .workers
            .lock()
            .map(|map| {
                map.values()
                    .map(|worker| {
                        (
                            worker.session_id.clone(),
                            worker.cwd.clone(),
                            worker.snapshot(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

        for (session_id, worker_cwd, snap) in worker_snaps {
            if let Some(ref expected) = norm_target {
                let norm_worker = Path::new(&worker_cwd)
                    .canonicalize()
                    .unwrap_or_else(|_| PathBuf::from(&worker_cwd));
                if *expected != norm_worker {
                    continue;
                }
            }
            by_id.insert(session_id, snap);
        }
        by_id.into_values().collect()
    }

    pub fn list_sessions(&self, cwd: Option<&str>) -> Vec<ClaudeSessionInfo> {
        let by_id: HashMap<String, ClaudeSessionInfo> = self
            .store()
            .list_sessions(cwd)
            .into_iter()
            .map(|info| (info.id.clone(), info))
            .collect();
        self.merge_live_workers(by_id, cwd)
    }

    pub async fn list_sessions_async(&self, cwd: Option<&str>) -> Vec<ClaudeSessionInfo> {
        let store = self.store();
        let cwd_owned = cwd.map(ToOwned::to_owned);
        let stored = tokio::task::spawn_blocking(move || store.list_sessions(cwd_owned.as_deref()))
            .await
            .unwrap_or_default();
        let by_id: HashMap<String, ClaudeSessionInfo> = stored
            .into_iter()
            .map(|info| (info.id.clone(), info))
            .collect();
        self.merge_live_workers(by_id, cwd)
    }

    fn find_live_worker_session(&self, session_id: &str) -> Option<ClaudeSessionInfo> {
        if let Ok(mut map) = self.workers.lock() {
            if let Some(worker) = map.get(session_id) {
                let snap = worker.snapshot();
                if snap.status != "offline" {
                    return Some(snap);
                }
                let dead = map.remove(session_id);
                drop(map);
                if let Some(w) = dead {
                    w.close();
                }
                return Some(snap);
            }
        }
        None
    }

    pub fn find_session(&self, session_id: &str) -> Option<ClaudeSessionInfo> {
        if let Some(snap) = self.find_live_worker_session(session_id) {
            return Some(snap);
        }
        let store = self.store();
        let path = store.path_for(session_id)?;
        ClaudeSessionStore::summary(&path, None)
    }

    pub async fn find_session_async(&self, session_id: &str) -> Option<ClaudeSessionInfo> {
        if let Some(snap) = self.find_live_worker_session(session_id) {
            return Some(snap);
        }
        let store = self.store();
        let sid = session_id.to_string();
        tokio::task::spawn_blocking(move || {
            let path = store.path_for(&sid)?;
            ClaudeSessionStore::summary(&path, None)
        })
        .await
        .ok()
        .flatten()
    }

    pub fn remember_session_prompt_mode(&self, session_id: &str, mode: PromptMode) {
        if let Ok(mut map) = self.session_prompt_modes.lock() {
            map.insert(session_id.to_ascii_lowercase(), mode);
        }
    }

    pub fn prompt_mode_for_session(&self, session_id: &str) -> PromptMode {
        self.session_prompt_modes
            .lock()
            .ok()
            .and_then(|map| map.get(&session_id.to_ascii_lowercase()).copied())
            .unwrap_or_default()
    }

    pub async fn ensure_worker(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        model: Option<String>,
        effort: Option<String>,
    ) -> Result<Arc<ManagedClaudeSession>, ClaudeError> {
        self.ensure_worker_with_mode(session_id, cwd, model, effort, None)
            .await
    }

    pub async fn ensure_worker_with_mode(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        model: Option<String>,
        effort: Option<String>,
        explicit_prompt_mode: Option<PromptMode>,
    ) -> Result<Arc<ManagedClaudeSession>, ClaudeError> {
        let canonical = Uuid::parse_str(session_id)
            .map_err(|_| ClaudeError::Rejected("无效的 Claude Code 会话 ID".into()))?
            .to_string();
        if let Some(mode) = explicit_prompt_mode {
            if mode.is_direct() {
                self.remember_session_prompt_mode(&canonical, mode);
            }
        }
        let prompt_mode =
            explicit_prompt_mode.unwrap_or_else(|| self.prompt_mode_for_session(&canonical));
        if let Ok(map) = self.workers.lock() {
            if let Some(existing) = map.get(&canonical) {
                if existing.is_alive() {
                    return Ok(Arc::clone(existing));
                }
            }
        }

        let store = self.store();
        let path = store.path_for(&canonical);
        let stored_info = path
            .as_deref()
            .and_then(|p| ClaudeSessionStore::summary(p, None));
        let resolved_cwd = match (stored_info.as_ref().and_then(|i| i.cwd.as_deref()), cwd) {
            (Some(s_cwd), _) => s_cwd.to_string(),
            (None, Some(arg_cwd)) => arg_cwd.to_string(),
            (None, None) => {
                return Err(ClaudeError::Rejected("无法定位 Claude Code 会话".into()));
            }
        };
        let worker = Arc::new(
            ManagedClaudeSession::start_with_mode(
                canonical.clone(),
                resolved_cwd,
                &self.config,
                &self.conflua_url,
                path.is_some(),
                stored_info
                    .as_ref()
                    .map(|i| i.name.clone())
                    .unwrap_or_else(|| "未命名会话".to_string()),
                model,
                stored_info.and_then(|i| i.model),
                effort,
                self.effort_resolver.clone(),
                prompt_mode,
                self.effective_activity_cb(),
                self.effective_terminal_cb(),
            )
            .await?,
        );
        if let Ok(mut map) = self.workers.lock() {
            if let Some(prev) = map.insert(canonical, Arc::clone(&worker)) {
                prev.close();
            }
        }
        Ok(worker)
    }

    pub async fn create_session(
        &self,
        working_path: &str,
        model: String,
        effort: Option<String>,
    ) -> Result<ClaudeSessionInfo, ClaudeError> {
        self.create_session_with_options(
            working_path,
            model,
            effort,
            SessionCreateOptions::default(),
        )
        .await
    }

    pub async fn create_session_with_options(
        &self,
        working_path: &str,
        model: String,
        effort: Option<String>,
        options: SessionCreateOptions,
    ) -> Result<ClaudeSessionInfo, ClaudeError> {
        let sid = crate::agent_setup::types::new_uuid_v4().to_string();
        self.remember_session_prompt_mode(&sid, options.prompt_mode);
        let worker = self
            .ensure_worker_with_mode(
                &sid,
                Some(working_path),
                Some(model),
                effort,
                Some(options.prompt_mode),
            )
            .await?;
        Ok(worker.snapshot())
    }

    pub async fn resume_session(
        &self,
        session_id: &str,
        cwd: Option<&str>,
    ) -> Result<ClaudeSessionInfo, ClaudeError> {
        self.resume_session_with_effort(session_id, cwd, None).await
    }

    pub async fn resume_session_with_effort(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        effort: Option<String>,
    ) -> Result<ClaudeSessionInfo, ClaudeError> {
        self.resume_session_with_options(session_id, cwd, effort, SessionCreateOptions::default())
            .await
    }

    pub async fn resume_session_with_options(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        effort: Option<String>,
        options: SessionCreateOptions,
    ) -> Result<ClaudeSessionInfo, ClaudeError> {
        let explicit_mode = options
            .prompt_mode
            .is_direct()
            .then_some(PromptMode::Direct);
        let worker = self
            .ensure_worker_with_mode(session_id, cwd, None, effort, explicit_mode)
            .await?;
        Ok(worker.snapshot())
    }

    pub fn close_session(&self, session_id: &str) -> bool {
        let canonical = Uuid::parse_str(session_id.trim())
            .map(|u| u.to_string())
            .unwrap_or_else(|_| session_id.trim().to_string());
        let removed = self.workers.lock().ok().and_then(|mut map| {
            map.remove(&canonical).or_else(|| {
                let key = map
                    .keys()
                    .find(|k| k.eq_ignore_ascii_case(&canonical))
                    .cloned()?;
                map.remove(&key)
            })
        });
        if let Some(worker) = removed {
            worker.close();
            true
        } else {
            false
        }
    }

    pub async fn interrupt(&self, session_id: &str) -> Result<ClaudeInterruptResult, ClaudeError> {
        let worker = self
            .workers
            .lock()
            .ok()
            .and_then(|map| map.get(session_id).cloned())
            .filter(|w| w.is_alive());
        match worker {
            Some(w) => w.interrupt().await,
            None => Ok(ClaudeInterruptResult {
                status: "not_running".to_string(),
                turn_id: None,
            }),
        }
    }

    fn cached_or_live_models(&self) -> Option<Vec<ClaudeModelOption>> {
        if let Ok(map) = self.workers.lock() {
            for worker in map.values() {
                if worker.is_alive() && !worker.models.is_empty() {
                    return Some(worker.models.clone());
                }
            }
        }
        if let Ok(cache) = self.model_cache.lock() {
            if let Some((fetched_at, models)) = cache.as_ref() {
                if fetched_at.elapsed() < CLAUDE_MODEL_CACHE_TTL && !models.is_empty() {
                    return Some(models.clone());
                }
            }
        }
        None
    }

    pub async fn list_models(&self) -> Result<Vec<ClaudeModelOption>, ClaudeError> {
        if let Some(models) = self.cached_or_live_models() {
            return Ok(models);
        }
        // Async singleflight: coalesce concurrent cache-miss refreshes onto one probe CLI process.
        let _sf = self.model_refresh_lock.lock().await;
        if let Some(models) = self.cached_or_live_models() {
            return Ok(models);
        }
        let probe_cwd = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .display()
            .to_string();
        let probe_id = crate::agent_setup::types::new_uuid_v4().to_string();
        let worker = ManagedClaudeSession::start(
            probe_id,
            probe_cwd,
            &self.config,
            &self.conflua_url,
            false,
            "probe".to_string(),
            None,
            None,
            None,
            None,
            Arc::new(|_| {}),
            Arc::new(|_, _, _| {}),
        )
        .await?;
        let models = worker.models.clone();
        worker.close();
        if !models.is_empty() {
            if let Ok(mut cache) = self.model_cache.lock() {
                *cache = Some((Instant::now(), models.clone()));
            }
        }
        Ok(models)
    }

    pub async fn model_catalog(&self, session_id: &str) -> Result<ClaudeModelCatalog, ClaudeError> {
        self.model_catalog_with_cwd(session_id, None).await
    }

    pub async fn model_catalog_with_cwd(
        &self,
        session_id: &str,
        cwd: Option<&str>,
    ) -> Result<ClaudeModelCatalog, ClaudeError> {
        self.model_catalog_with_cwd_and_effort(session_id, cwd, None)
            .await
    }

    pub async fn model_catalog_with_cwd_and_effort(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        effort: Option<String>,
    ) -> Result<ClaudeModelCatalog, ClaudeError> {
        let worker = self.ensure_worker(session_id, cwd, None, effort).await?;
        Ok(worker.catalog())
    }

    pub async fn update_model(
        &self,
        session_id: &str,
        cwd: Option<&str>,
        model: &str,
        effort: Option<&str>,
    ) -> Result<ClaudeModelCatalog, ClaudeError> {
        let worker = self.ensure_worker(session_id, cwd, None, None).await?;
        worker.set_model(model, effort).await
    }

    pub async fn list_mcp_servers(
        &self,
        session_id: &str,
    ) -> Result<Vec<ClaudeMcpServerOption>, ClaudeError> {
        self.list_mcp_servers_with_cwd(session_id, None).await
    }

    pub async fn list_mcp_servers_with_cwd(
        &self,
        session_id: &str,
        cwd: Option<&str>,
    ) -> Result<Vec<ClaudeMcpServerOption>, ClaudeError> {
        let worker = self.ensure_worker(session_id, cwd, None, None).await?;
        Ok(worker.mcp_catalog().await)
    }

    pub fn close_all(&self) {
        let workers: Vec<_> = self
            .workers
            .lock()
            .map(|mut map| map.drain().map(|(_, w)| w).collect())
            .unwrap_or_default();
        for worker in workers {
            worker.close();
        }
    }
}
