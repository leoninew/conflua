//! Agent environment detection, install guides, and background install job state machine.

pub mod catalog;
pub mod locator;
pub mod runner;
pub mod service;
pub mod types;

pub use catalog::{
    build_install_guide, check_prerequisites, detect_platform, get_catalog_entry,
    get_platform_spec, runtime_for_command_name, AgentCatalogEntry, PlatformInstallSpec,
    GIT_BASH_DOCS_URL,
};
pub use locator::{
    default_executable_candidates, fallback_agent_executable, is_explicit_path,
    parse_version_output, probe_agent_version, refreshed_user_path_dirs, resolve_agent_executable,
    which_in_env, ExecutableProbe, VERSION_PROBE_TIMEOUT_SECONDS, VERSION_TEXT_MAX_LENGTH,
};
pub use runner::{
    build_install_env, build_proxy_env, build_windows_login_script, build_windows_wrapper_script,
    LocalAgentEnvironmentInspector, LocalAgentInstaller,
};
pub use service::{
    AgentEnvironmentInspector, AgentInstallerRunner, AgentSetupPreferencesProvider,
    AgentSetupService, InstallSucceededCallback, DEFAULT_INSTALL_TIMEOUT_SECONDS,
    DEFAULT_MAX_LOG_LINES, DEFAULT_MAX_LOG_LINE_LENGTH, DEFAULT_PROBE_CACHE_TTL_SECONDS,
};
pub use types::{
    runtime_key, AgentAlternativeInstall, AgentInstallGuide, AgentInstallJob,
    AgentInstallJobResponse, AgentInstallJobStatus, AgentInstallShell, AgentInstallStatus,
    AgentInstallStatusResponse, AgentPrefEntry, AgentPrerequisite, AgentRecommendedInstall,
    AgentSetupDetailResponse, AgentSetupError, AgentSetupItem, AgentSetupPlatform,
    AgentsSetupSnapshot, InstallCancellation, InstallExecutionResult, OpenLoginTerminalResponse,
    ProbeSnapshot, ALL_AGENT_RUNTIMES,
};

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use std::time::Duration;

    use conflua_domain::models::AgentRuntime;

    use super::*;

    struct FakePrefs;
    impl AgentSetupPreferencesProvider for FakePrefs {
        fn get_agent_prefs(&self, runtime: AgentRuntime) -> AgentPrefEntry {
            AgentPrefEntry {
                path: get_catalog_entry(runtime).default_command.to_string(),
                https_proxy: String::new(),
            }
        }
    }

    struct FakeInspector {
        probes: Arc<AtomicUsize>,
        installed: Arc<std::sync::atomic::AtomicBool>,
    }
    impl AgentEnvironmentInspector for FakeInspector {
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
            build_install_guide(runtime, AgentSetupPlatform::Macos)
        }
        fn probe(&self, runtime: AgentRuntime, configured_path: &str) -> ProbeSnapshot {
            self.probes.fetch_add(1, Ordering::SeqCst);
            let is_ok = self.installed.load(Ordering::SeqCst);
            ProbeSnapshot {
                runtime,
                status: if is_ok {
                    AgentInstallStatus::Installed
                } else {
                    AgentInstallStatus::Missing
                },
                configured_path: configured_path.to_string(),
                resolved_path: is_ok.then(|| "/usr/local/bin/claude".to_string()),
                detected_default_path: None,
                version: is_ok.then(|| "1.2.3".to_string()),
                prerequisites: Vec::new(),
            }
        }
    }

    struct FakeInstaller {
        installed: Arc<std::sync::atomic::AtomicBool>,
    }
    impl AgentInstallerRunner for FakeInstaller {
        fn ensure_install_available(&self, _runtime: AgentRuntime) -> Result<(), AgentSetupError> {
            Ok(())
        }
        fn run_install(
            &self,
            _runtime: AgentRuntime,
            _https_proxy: &str,
            _timeout_secs: f64,
            on_log: &(dyn Fn(&str) + Send + Sync),
            _cancellation: &InstallCancellation,
        ) -> Result<InstallExecutionResult, AgentSetupError> {
            on_log("line 1");
            on_log("line 2");
            on_log("line 3");
            self.installed.store(true, Ordering::SeqCst);
            Ok(InstallExecutionResult {
                exit_code: Some(0),
                ..Default::default()
            })
        }
        fn open_login_terminal(
            &self,
            runtime: AgentRuntime,
            _resolved_path: &str,
            _https_proxy: &str,
        ) -> Result<String, AgentSetupError> {
            Ok(get_catalog_entry(runtime).login_command.to_string())
        }
    }

    #[test]
    fn parses_version_output_and_catalog_guides() {
        assert_eq!(
            parse_version_output("claude version v1.2.3-beta.1\n", ""),
            Some("1.2.3-beta.1".to_string())
        );
        assert_eq!(parse_version_output("", "2.0.1"), Some("2.0.1".to_string()));
        assert_eq!(parse_version_output("", ""), None);

        let guide = build_install_guide(AgentRuntime::Claude, AgentSetupPlatform::Macos);
        assert!(guide.recommended.command.contains("claude.ai/install.sh"));
        assert_eq!(
            runtime_for_command_name("AGY.EXE"),
            Some(AgentRuntime::Antigravity)
        );
    }

    #[test]
    fn agent_setup_service_caches_probes_and_runs_install_callback() {
        let probes = Arc::new(AtomicUsize::new(0));
        let installed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let callback_hits = Arc::new(AtomicUsize::new(0));
        let cb_clone = Arc::clone(&callback_hits);

        let service = AgentSetupService::new(
            Arc::new(FakePrefs),
            Arc::new(FakeInspector {
                probes: Arc::clone(&probes),
                installed: Arc::clone(&installed),
            }),
            Arc::new(FakeInstaller {
                installed: Arc::clone(&installed),
            }),
        )
        .with_log_limits(2, 100)
        .with_on_install_succeeded(Arc::new(move |rt| {
            assert_eq!(rt, AgentRuntime::Claude);
            cb_clone.fetch_add(1, Ordering::SeqCst);
            true
        }));

        let first = service.get_agent_setup(AgentRuntime::Claude, false, true);
        assert_eq!(first.agent.status, AgentInstallStatus::Missing);
        let second = service.get_agent_setup(AgentRuntime::Claude, false, true);
        assert_eq!(second.agent.status, AgentInstallStatus::Missing);
        assert_eq!(
            probes.load(Ordering::SeqCst),
            1,
            "cache must avoid re-probe"
        );

        let started = service.start_install(AgentRuntime::Claude).unwrap();
        assert!(started.job.is_some());

        let finished = service
            .wait_for_job(AgentRuntime::Claude, Duration::from_secs(5))
            .expect("job status present");
        assert_eq!(finished.status, AgentInstallJobStatus::Succeeded);
        assert!(finished.plugin_sync_triggered);
        assert!(finished.logs_truncated);
        assert_eq!(finished.logs, vec!["line 2", "line 3"]);
        assert_eq!(callback_hits.load(Ordering::SeqCst), 1);

        let status_after = service.get_install_status(AgentRuntime::Claude, Some(2), true);
        assert_eq!(status_after.job.unwrap().logs, vec!["line 3"]);
        assert_eq!(
            status_after.agent.unwrap().status,
            AgentInstallStatus::Installed
        );
    }

    #[test]
    fn install_job_serializes_nullable_fields_and_conflict_code_matches_python() {
        assert_eq!(
            AgentSetupError::Conflict(AgentRuntime::Codex).code(),
            "agent_install_in_progress"
        );
        assert_eq!(
            AgentSetupError::NotInstalled(AgentRuntime::Codex).http_status(),
            409
        );

        let job = AgentInstallJob {
            job_id: "job_1".into(),
            runtime: AgentRuntime::Codex,
            status: AgentInstallJobStatus::Running,
            using_proxy: false,
            started_at: chrono::Utc::now(),
            finished_at: None,
            exit_code: None,
            error_code: None,
            error_message: None,
            log_cursor: 0,
            logs: Vec::new(),
            logs_truncated: false,
            plugin_sync_triggered: false,
        };
        let value = serde_json::to_value(&job).unwrap();
        let obj = value.as_object().unwrap();
        for key in ["finishedAt", "exitCode", "errorCode", "errorMessage"] {
            assert!(obj.contains_key(key), "missing key {key} in {value}");
            assert!(obj[key].is_null(), "expected null for {key}, got {value}");
        }
    }

    #[test]
    fn windows_registry_path_parsing_and_env_expansion() {
        let reg_output = "\r\nHKEY_CURRENT_USER\\Environment\r\n    Path    REG_EXPAND_SZ    %LOCALAPPDATA%\\Programs\\Codex;\"C:\\Tools\\Bin\";\r\n";
        let raw_entries = locator::parse_reg_query_path_output(reg_output);
        assert_eq!(
            raw_entries,
            vec![
                r"%LOCALAPPDATA%\Programs\Codex".to_string(),
                r"C:\Tools\Bin".to_string(),
            ]
        );
        let mut env = std::collections::BTreeMap::new();
        env.insert("LOCALAPPDATA".into(), r"C:\Users\demo\AppData\Local".into());
        assert_eq!(
            locator::expand_windows_vars(&raw_entries[0], &env),
            r"C:\Users\demo\AppData\Local\Programs\Codex"
        );
    }
}
