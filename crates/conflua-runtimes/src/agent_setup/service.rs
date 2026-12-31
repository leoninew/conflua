use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;
use conflua_domain::models::AgentRuntime;

use super::types::{
    new_uuid_v4, runtime_key, AgentInstallGuide, AgentInstallJob, AgentInstallJobResponse,
    AgentInstallJobStatus, AgentInstallStatus, AgentInstallStatusResponse, AgentPrefEntry,
    AgentSetupDetailResponse, AgentSetupError, AgentSetupItem, AgentSetupPlatform,
    AgentsSetupSnapshot, InstallCancellation, InstallExecutionResult, OpenLoginTerminalResponse,
    ProbeSnapshot, ALL_AGENT_RUNTIMES,
};

pub const DEFAULT_PROBE_CACHE_TTL_SECONDS: f64 = 15.0;
pub const DEFAULT_INSTALL_TIMEOUT_SECONDS: f64 = 600.0;
pub const DEFAULT_MAX_LOG_LINES: usize = 400;
pub const DEFAULT_MAX_LOG_LINE_LENGTH: usize = 500;

pub trait AgentSetupPreferencesProvider: Send + Sync {
    fn get_agent_prefs(&self, runtime: AgentRuntime) -> AgentPrefEntry;
}

pub trait AgentEnvironmentInspector: Send + Sync {
    fn platform(&self) -> AgentSetupPlatform;
    fn can_install(&self) -> bool;
    fn can_open_login_terminal(&self) -> bool;
    fn build_guide(&self, runtime: AgentRuntime) -> AgentInstallGuide;
    fn probe(&self, runtime: AgentRuntime, configured_path: &str) -> ProbeSnapshot;
}

pub trait AgentInstallerRunner: Send + Sync {
    fn ensure_install_available(&self, runtime: AgentRuntime) -> Result<(), AgentSetupError>;

    fn run_install(
        &self,
        runtime: AgentRuntime,
        https_proxy: &str,
        timeout_secs: f64,
        on_log: &(dyn Fn(&str) + Send + Sync),
        cancellation: &InstallCancellation,
    ) -> Result<InstallExecutionResult, AgentSetupError>;

    fn open_login_terminal(
        &self,
        runtime: AgentRuntime,
        resolved_path: &str,
        https_proxy: &str,
    ) -> Result<String, AgentSetupError>;
}

pub type InstallSucceededCallback = Arc<dyn Fn(AgentRuntime) -> bool + Send + Sync>;

struct CachedProbe {
    configured_path: String,
    snapshot: ProbeSnapshot,
    recorded_at: Instant,
}

struct InstallJobState {
    job_id: String,
    runtime: AgentRuntime,
    status: AgentInstallJobStatus,
    using_proxy: bool,
    started_at: chrono::DateTime<Utc>,
    finished_at: Option<chrono::DateTime<Utc>>,
    exit_code: Option<i32>,
    error_code: Option<String>,
    error_message: Option<String>,
    plugin_sync_triggered: bool,
    cancellation: InstallCancellation,
    max_log_lines: usize,
    max_log_line_length: usize,
    entries: VecDeque<(usize, String)>,
    next_index: usize,
    logs_truncated: bool,
    handle: Option<thread::JoinHandle<()>>,
}

impl InstallJobState {
    fn append_log(&mut self, raw_line: &str) {
        let trimmed = raw_line.trim_end_matches(['\r', '\n']);
        let cleaned: String = trimmed.chars().take(self.max_log_line_length).collect();
        if self.entries.len() >= self.max_log_lines {
            self.entries.pop_front();
            self.logs_truncated = true;
        }
        self.entries.push_back((self.next_index, cleaned));
        self.next_index += 1;
    }

    fn snapshot(&self, after: Option<usize>) -> AgentInstallJob {
        let logs: Vec<String> = match after {
            None => self.entries.iter().map(|(_, text)| text.clone()).collect(),
            Some(cursor) => self
                .entries
                .iter()
                .filter(|(idx, _)| *idx >= cursor)
                .map(|(_, text)| text.clone())
                .collect(),
        };
        AgentInstallJob {
            job_id: self.job_id.clone(),
            runtime: self.runtime,
            status: self.status,
            using_proxy: self.using_proxy,
            started_at: self.started_at,
            finished_at: self.finished_at,
            exit_code: self.exit_code,
            error_code: self.error_code.clone(),
            error_message: self.error_message.clone(),
            log_cursor: self.next_index,
            logs,
            logs_truncated: self.logs_truncated,
            plugin_sync_triggered: self.plugin_sync_triggered,
        }
    }
}

struct ServiceInner {
    cache: HashMap<&'static str, CachedProbe>,
    jobs: HashMap<&'static str, Arc<Mutex<InstallJobState>>>,
}

#[derive(Clone)]
pub struct AgentSetupService {
    preferences: Arc<dyn AgentSetupPreferencesProvider>,
    inspector: Arc<dyn AgentEnvironmentInspector>,
    installer: Arc<dyn AgentInstallerRunner>,
    on_install_succeeded: Option<InstallSucceededCallback>,
    cache_ttl: Duration,
    install_timeout_secs: f64,
    max_log_lines: usize,
    max_log_line_length: usize,
    inner: Arc<Mutex<ServiceInner>>,
}

impl AgentSetupService {
    pub fn new(
        preferences: Arc<dyn AgentSetupPreferencesProvider>,
        inspector: Arc<dyn AgentEnvironmentInspector>,
        installer: Arc<dyn AgentInstallerRunner>,
    ) -> Self {
        Self {
            preferences,
            inspector,
            installer,
            on_install_succeeded: None,
            cache_ttl: Duration::from_secs_f64(DEFAULT_PROBE_CACHE_TTL_SECONDS),
            install_timeout_secs: DEFAULT_INSTALL_TIMEOUT_SECONDS,
            max_log_lines: DEFAULT_MAX_LOG_LINES,
            max_log_line_length: DEFAULT_MAX_LOG_LINE_LENGTH,
            inner: Arc::new(Mutex::new(ServiceInner {
                cache: HashMap::new(),
                jobs: HashMap::new(),
            })),
        }
    }

    pub fn with_on_install_succeeded(mut self, callback: InstallSucceededCallback) -> Self {
        self.on_install_succeeded = Some(callback);
        self
    }

    pub fn with_cache_ttl(mut self, ttl: Duration) -> Self {
        self.cache_ttl = ttl;
        self
    }

    pub fn with_log_limits(mut self, max_lines: usize, max_line_length: usize) -> Self {
        self.max_log_lines = max_lines.max(1);
        self.max_log_line_length = max_line_length.max(1);
        self
    }

    pub fn with_install_timeout_secs(mut self, timeout_secs: f64) -> Self {
        self.install_timeout_secs = timeout_secs.max(0.1);
        self
    }

    pub fn invalidate_cache(&self, runtime: Option<AgentRuntime>) {
        if let Ok(mut inner) = self.inner.lock() {
            match runtime {
                None => inner.cache.clear(),
                Some(rt) => {
                    inner.cache.remove(rt.as_str());
                }
            }
        }
    }

    pub fn get_all_setup(&self, refresh: bool, local_access: bool) -> AgentsSetupSnapshot {
        let items: Vec<(AgentRuntime, AgentSetupItem)> = thread::scope(|scope| {
            let handles: Vec<_> = ALL_AGENT_RUNTIMES
                .into_iter()
                .map(|runtime| {
                    scope.spawn(move || {
                        (
                            runtime,
                            self.build_setup_item(runtime, refresh, local_access, None),
                        )
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().expect("agent setup probe thread panicked"))
                .collect()
        });
        let mut agents = BTreeMap::new();
        for (runtime, item) in items {
            agents.insert(runtime_key(runtime).to_string(), item);
        }
        AgentsSetupSnapshot {
            platform: self.inspector.platform(),
            can_install: if local_access {
                self.inspector.can_install()
            } else {
                false
            },
            can_open_login_terminal: if local_access {
                self.inspector.can_open_login_terminal()
            } else {
                false
            },
            agents,
        }
    }

    pub fn get_agent_setup(
        &self,
        runtime: AgentRuntime,
        refresh: bool,
        local_access: bool,
    ) -> AgentSetupDetailResponse {
        let agent = self.build_setup_item(runtime, refresh, local_access, None);
        AgentSetupDetailResponse {
            platform: self.inspector.platform(),
            can_install: if local_access {
                self.inspector.can_install()
            } else {
                false
            },
            can_open_login_terminal: if local_access {
                self.inspector.can_open_login_terminal()
            } else {
                false
            },
            agent,
        }
    }

    pub fn start_install(
        &self,
        runtime: AgentRuntime,
    ) -> Result<AgentInstallJobResponse, AgentSetupError> {
        let prefs = self.preferences.get_agent_prefs(runtime);
        let https_proxy = prefs.https_proxy.trim().to_string();

        if let Ok(inner) = self.inner.lock() {
            if let Some(existing) = inner.jobs.get(runtime.as_str()) {
                if existing
                    .lock()
                    .is_ok_and(|s| s.status == AgentInstallJobStatus::Running)
                {
                    return Err(AgentSetupError::Conflict(runtime));
                }
            }
        }

        self.installer.ensure_install_available(runtime)?;

        let job_state = Arc::new(Mutex::new(InstallJobState {
            job_id: format!("job_{}", &new_uuid_v4().simple().to_string()[..16]),
            runtime,
            status: AgentInstallJobStatus::Running,
            using_proxy: !https_proxy.is_empty(),
            started_at: Utc::now(),
            finished_at: None,
            exit_code: None,
            error_code: None,
            error_message: None,
            plugin_sync_triggered: false,
            cancellation: InstallCancellation::new(),
            max_log_lines: self.max_log_lines,
            max_log_line_length: self.max_log_line_length,
            entries: VecDeque::new(),
            next_index: 0,
            logs_truncated: false,
            handle: None,
        }));

        let initial_snapshot = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = inner.jobs.get(runtime.as_str()) {
                if existing
                    .lock()
                    .is_ok_and(|s| s.status == AgentInstallJobStatus::Running)
                {
                    return Err(AgentSetupError::Conflict(runtime));
                }
            }
            inner.jobs.insert(runtime.as_str(), Arc::clone(&job_state));
            job_state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .snapshot(None)
        };

        let svc = self.clone();
        let state_for_thread = Arc::clone(&job_state);
        let handle = thread::spawn(move || {
            svc.run_install_job(state_for_thread, https_proxy);
        });
        if let Ok(mut guard) = job_state.lock() {
            guard.handle = Some(handle);
        }

        Ok(AgentInstallJobResponse {
            job: Some(initial_snapshot),
        })
    }

    pub fn get_install_status(
        &self,
        runtime: AgentRuntime,
        after: Option<usize>,
        local_access: bool,
    ) -> AgentInstallStatusResponse {
        if !local_access {
            return AgentInstallStatusResponse {
                job: None,
                agent: None,
            };
        }
        let job_arc = self
            .inner
            .lock()
            .ok()
            .and_then(|inner| inner.jobs.get(runtime.as_str()).cloned());
        let Some(job_arc) = job_arc else {
            return AgentInstallStatusResponse {
                job: None,
                agent: None,
            };
        };
        let job = job_arc
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot(after);
        if job.status == AgentInstallJobStatus::Running {
            return AgentInstallStatusResponse {
                job: Some(job),
                agent: None,
            };
        }
        let agent = self.build_setup_item(runtime, false, true, Some(job.clone()));
        AgentInstallStatusResponse {
            job: Some(job),
            agent: Some(agent),
        }
    }

    pub fn cancel_install(
        &self,
        runtime: AgentRuntime,
    ) -> Result<AgentInstallJobResponse, AgentSetupError> {
        let job_arc = self
            .inner
            .lock()
            .ok()
            .and_then(|inner| inner.jobs.get(runtime.as_str()).cloned())
            .ok_or(AgentSetupError::NotFound(runtime))?;
        let (is_running, cancellation) = {
            let guard = job_arc.lock().unwrap_or_else(|e| e.into_inner());
            (
                guard.status == AgentInstallJobStatus::Running,
                guard.cancellation.clone(),
            )
        };
        if is_running {
            cancellation.cancel();
            let deadline = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < deadline {
                let done = job_arc
                    .lock()
                    .is_ok_and(|s| s.status != AgentInstallJobStatus::Running);
                if done {
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }
        }
        let snapshot = job_arc
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .snapshot(None);
        Ok(AgentInstallJobResponse {
            job: Some(snapshot),
        })
    }

    /// Cancel all running install jobs and wait up to `wait_timeout` for them to exit cleanly.
    pub fn close(&self, wait_timeout: Duration) {
        let jobs: Vec<Arc<Mutex<InstallJobState>>> = self
            .inner
            .lock()
            .ok()
            .map(|inner| inner.jobs.values().cloned().collect())
            .unwrap_or_default();
        let mut active = Vec::new();
        for job_arc in jobs {
            if let Ok(guard) = job_arc.lock() {
                if guard.status == AgentInstallJobStatus::Running {
                    guard.cancellation.cancel();
                    active.push(job_arc.clone());
                }
            }
        }
        if active.is_empty() {
            return;
        }
        let deadline = Instant::now() + wait_timeout;
        while Instant::now() < deadline {
            let all_done = active.iter().all(|job_arc| {
                job_arc
                    .lock()
                    .is_ok_and(|s| s.status != AgentInstallJobStatus::Running)
            });
            if all_done {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
    }

    pub fn open_login_terminal(
        &self,
        runtime: AgentRuntime,
    ) -> Result<OpenLoginTerminalResponse, AgentSetupError> {
        let prefs = self.preferences.get_agent_prefs(runtime);
        let mut probe = self.probe_cached(runtime, &prefs.path, false);
        if probe.status != AgentInstallStatus::Installed || probe.resolved_path.is_none() {
            probe = self.probe_cached(runtime, &prefs.path, true);
        }
        let resolved_path = probe
            .resolved_path
            .filter(|_| probe.status == AgentInstallStatus::Installed)
            .ok_or(AgentSetupError::NotInstalled(runtime))?;
        let command = self.installer.open_login_terminal(
            runtime,
            &resolved_path,
            prefs.https_proxy.trim(),
        )?;
        Ok(OpenLoginTerminalResponse {
            launched: true,
            command,
        })
    }

    pub fn wait_for_job(
        &self,
        runtime: AgentRuntime,
        timeout: Duration,
    ) -> Option<AgentInstallJob> {
        let deadline = Instant::now() + timeout;
        loop {
            let snap = self.get_install_status(runtime, None, true).job?;
            if snap.status != AgentInstallJobStatus::Running || Instant::now() >= deadline {
                return Some(snap);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn probe_cached(
        &self,
        runtime: AgentRuntime,
        configured_path: &str,
        refresh: bool,
    ) -> ProbeSnapshot {
        if !refresh && !self.cache_ttl.is_zero() {
            if let Ok(inner) = self.inner.lock() {
                if let Some(cached) = inner.cache.get(runtime.as_str()) {
                    if cached.configured_path == configured_path
                        && cached.recorded_at.elapsed() < self.cache_ttl
                    {
                        return cached.snapshot.clone();
                    }
                }
            }
        }
        let snapshot = self.inspector.probe(runtime, configured_path);
        if let Ok(mut inner) = self.inner.lock() {
            inner.cache.insert(
                runtime.as_str(),
                CachedProbe {
                    configured_path: configured_path.to_string(),
                    snapshot: snapshot.clone(),
                    recorded_at: Instant::now(),
                },
            );
        }
        snapshot
    }

    fn build_setup_item(
        &self,
        runtime: AgentRuntime,
        refresh: bool,
        local_access: bool,
        job_override: Option<AgentInstallJob>,
    ) -> AgentSetupItem {
        let prefs = self.preferences.get_agent_prefs(runtime);
        let probe = self.probe_cached(runtime, &prefs.path, refresh);
        let guide = self.inspector.build_guide(runtime);
        let install_job = if !local_access {
            None
        } else if let Some(over) = job_override {
            Some(over)
        } else {
            self.inner
                .lock()
                .ok()
                .and_then(|inner| inner.jobs.get(runtime.as_str()).cloned())
                .and_then(|arc| arc.lock().ok().map(|s| s.snapshot(None)))
        };

        AgentSetupItem {
            runtime,
            status: probe.status,
            configured_path: probe.configured_path,
            resolved_path: probe.resolved_path,
            detected_default_path: probe.detected_default_path,
            version: probe.version,
            https_proxy: prefs.https_proxy,
            prerequisites: probe.prerequisites,
            guide,
            install_job,
        }
    }

    fn run_install_job(&self, state: Arc<Mutex<InstallJobState>>, https_proxy: String) {
        let (runtime, cancellation) = {
            let guard = state.lock().unwrap_or_else(|e| e.into_inner());
            (guard.runtime, guard.cancellation.clone())
        };
        let state_for_log = Arc::clone(&state);
        let on_log = move |line: &str| {
            if let Ok(mut guard) = state_for_log.lock() {
                guard.append_log(line);
            }
        };

        let (final_status, exit_code, error_code, error_message) = match self.installer.run_install(
            runtime,
            &https_proxy,
            self.install_timeout_secs,
            &on_log,
            &cancellation,
        ) {
            Ok(res) => {
                if res.cancelled || cancellation.is_cancelled() {
                    (
                        AgentInstallJobStatus::Cancelled,
                        res.exit_code,
                        Some("install_cancelled".to_string()),
                        res.error_message
                            .or_else(|| Some("Installation was cancelled".to_string())),
                    )
                } else if res.timed_out {
                    (
                        AgentInstallJobStatus::Failed,
                        res.exit_code,
                        res.error_code
                            .or_else(|| Some("install_timeout".to_string())),
                        res.error_message.or_else(|| {
                            Some(format!(
                                "Installation timed out after {}s",
                                self.install_timeout_secs as u64
                            ))
                        }),
                    )
                } else if res.exit_code == Some(0) {
                    (AgentInstallJobStatus::Succeeded, res.exit_code, None, None)
                } else {
                    (
                        AgentInstallJobStatus::Failed,
                        res.exit_code,
                        res.error_code
                            .or_else(|| Some("install_failed".to_string())),
                        res.error_message.or_else(|| {
                            let code_label = res
                                .exit_code
                                .map(|c| c.to_string())
                                .unwrap_or_else(|| "unknown".to_string());
                            Some(format!("Installer exited with code {code_label}"))
                        }),
                    )
                }
            }
            Err(err) => {
                if cancellation.is_cancelled() {
                    (
                        AgentInstallJobStatus::Cancelled,
                        None,
                        Some("install_cancelled".to_string()),
                        Some("Installation was cancelled".to_string()),
                    )
                } else {
                    (
                        AgentInstallJobStatus::Failed,
                        None,
                        Some(err.code().to_string()),
                        Some(err.to_string()),
                    )
                }
            }
        };

        let mut plugin_sync_triggered = false;
        self.invalidate_cache(Some(runtime));
        let prefs = self.preferences.get_agent_prefs(runtime);
        let refreshed = self.probe_cached(runtime, &prefs.path, true);
        if final_status == AgentInstallJobStatus::Succeeded {
            if refreshed.status == AgentInstallStatus::Installed {
                if let Some(cb) = &self.on_install_succeeded {
                    plugin_sync_triggered = cb(runtime);
                }
            } else {
                on_log("[conflua] Installer exited with code 0, but the executable was not detected at the configured path.");
            }
        }

        if let Ok(mut guard) = state.lock() {
            guard.status = final_status;
            guard.finished_at = Some(Utc::now());
            guard.exit_code = exit_code;
            guard.error_code = error_code;
            guard.error_message = error_message;
            guard.plugin_sync_triggered = plugin_sync_triggered;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct StaticPrefs;

    impl AgentSetupPreferencesProvider for StaticPrefs {
        fn get_agent_prefs(&self, runtime: AgentRuntime) -> AgentPrefEntry {
            AgentPrefEntry {
                path: runtime.as_str().to_string(),
                https_proxy: String::new(),
            }
        }
    }

    struct SlowInspector {
        delay: Duration,
        in_flight: AtomicUsize,
        max_in_flight: AtomicUsize,
    }

    impl AgentEnvironmentInspector for SlowInspector {
        fn platform(&self) -> AgentSetupPlatform {
            AgentSetupPlatform::Macos
        }

        fn can_install(&self) -> bool {
            true
        }

        fn can_open_login_terminal(&self) -> bool {
            true
        }

        fn build_guide(&self, runtime: AgentRuntime) -> AgentInstallGuide {
            crate::agent_setup::catalog::build_install_guide(runtime, AgentSetupPlatform::Macos)
        }

        fn probe(&self, runtime: AgentRuntime, configured_path: &str) -> ProbeSnapshot {
            let cur = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_in_flight.fetch_max(cur, Ordering::SeqCst);
            thread::sleep(self.delay);
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            ProbeSnapshot {
                runtime,
                status: AgentInstallStatus::Installed,
                configured_path: configured_path.to_string(),
                resolved_path: Some(format!("/usr/local/bin/{configured_path}")),
                detected_default_path: None,
                version: Some("1.0.0".to_string()),
                prerequisites: Vec::new(),
            }
        }
    }

    struct NoopInstaller;

    impl AgentInstallerRunner for NoopInstaller {
        fn ensure_install_available(&self, _runtime: AgentRuntime) -> Result<(), AgentSetupError> {
            Ok(())
        }

        fn run_install(
            &self,
            _runtime: AgentRuntime,
            _https_proxy: &str,
            _timeout_secs: f64,
            _on_log: &(dyn Fn(&str) + Send + Sync),
            _cancellation: &InstallCancellation,
        ) -> Result<InstallExecutionResult, AgentSetupError> {
            Ok(InstallExecutionResult::default())
        }

        fn open_login_terminal(
            &self,
            _runtime: AgentRuntime,
            _resolved_path: &str,
            _https_proxy: &str,
        ) -> Result<String, AgentSetupError> {
            Ok(String::new())
        }
    }

    #[test]
    fn get_all_setup_probes_all_four_runtimes_concurrently() {
        let inspector = Arc::new(SlowInspector {
            delay: Duration::from_millis(80),
            in_flight: AtomicUsize::new(0),
            max_in_flight: AtomicUsize::new(0),
        });
        let svc = AgentSetupService::new(
            Arc::new(StaticPrefs),
            inspector.clone(),
            Arc::new(NoopInstaller),
        );

        let started = Instant::now();
        let snapshot = svc.get_all_setup(true, true);
        let elapsed = started.elapsed();

        assert_eq!(snapshot.agents.len(), ALL_AGENT_RUNTIMES.len());
        assert!(
            inspector.max_in_flight.load(Ordering::SeqCst) >= 2,
            "expected concurrent runtime probes, max_in_flight={}",
            inspector.max_in_flight.load(Ordering::SeqCst)
        );
        assert!(
            elapsed < Duration::from_millis(280),
            "expected parallel 4-runtime probe to beat serial 320ms, took {elapsed:?}"
        );
    }
}
