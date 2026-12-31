use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

use conflua_domain::models::AgentRuntime;

use super::catalog::{
    build_install_guide, check_prerequisites, detect_platform, get_catalog_entry, get_platform_spec,
};
use super::locator::{
    probe_agent_version_for_runtime_with_env, resolve_agent_executable, which_in_env,
    VERSION_PROBE_TIMEOUT_SECONDS,
};
use super::service::{AgentEnvironmentInspector, AgentInstallerRunner};
use super::types::{
    AgentInstallGuide, AgentInstallStatus, AgentSetupError, AgentSetupPlatform,
    InstallCancellation, InstallExecutionResult, ProbeSnapshot,
};

fn ps_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub fn build_install_env(
    runtime: AgentRuntime,
    https_proxy: &str,
    base_env: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut env = crate::process::sanitize_host_terminal_env(base_env);
    env.insert("NO_COLOR".to_string(), "1".to_string());
    env.insert("CI".to_string(), "1".to_string());
    let entry = get_catalog_entry(runtime);
    for (k, v) in entry.extra_install_env {
        env.insert(k.to_string(), v.to_string());
    }
    let proxy = https_proxy.trim();
    if !proxy.is_empty() {
        env.insert("HTTPS_PROXY".to_string(), proxy.to_string());
        env.insert("https_proxy".to_string(), proxy.to_string());
        env.insert("HTTP_PROXY".to_string(), proxy.to_string());
        env.insert("http_proxy".to_string(), proxy.to_string());
    }
    env
}

pub fn build_proxy_env(
    https_proxy: &str,
    base_env: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut env = crate::process::sanitize_host_terminal_env(base_env);
    let proxy = https_proxy.trim();
    if !proxy.is_empty() {
        env.insert("HTTPS_PROXY".to_string(), proxy.to_string());
        env.insert("https_proxy".to_string(), proxy.to_string());
        env.insert("HTTP_PROXY".to_string(), proxy.to_string());
        env.insert("http_proxy".to_string(), proxy.to_string());
    }
    env
}

pub fn build_windows_wrapper_script(downloaded_script: &Path) -> String {
    let quoted = ps_single_quote(&downloaded_script.to_string_lossy());
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n\
         if ($env:HTTPS_PROXY) {{\n\
           [System.Net.WebRequest]::DefaultWebProxy = New-Object System.Net.WebProxy($env:HTTPS_PROXY)\n\
         }}\n\
         & {quoted}\n\
         if ($null -ne $LASTEXITCODE) {{\n\
           exit $LASTEXITCODE\n\
         }}\n"
    )
}

pub fn build_windows_login_script(
    resolved_path: &str,
    login_args: &[&str],
    https_proxy: &str,
) -> String {
    let mut lines = vec![
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12"
            .to_string(),
    ];
    let proxy = https_proxy.trim();
    if !proxy.is_empty() {
        let quoted_proxy = ps_single_quote(proxy);
        lines.push(format!("$env:HTTPS_PROXY = {quoted_proxy}"));
        lines.push(format!("$env:https_proxy = {quoted_proxy}"));
        lines.push(format!("$env:HTTP_PROXY = {quoted_proxy}"));
        lines.push(format!("$env:http_proxy = {quoted_proxy}"));
        lines.push(
            "[System.Net.WebRequest]::DefaultWebProxy = New-Object System.Net.WebProxy($env:HTTPS_PROXY)"
                .to_string(),
        );
    }
    let mut parts = vec![ps_single_quote(resolved_path)];
    for arg in login_args {
        parts.push(ps_single_quote(arg));
    }
    lines.push(format!("& {}", parts.join(" ")));
    format!("{}\n", lines.join("\n"))
}

fn find_windows_powershell(env: &BTreeMap<String, String>) -> Option<String> {
    which_in_env("pwsh", env, AgentSetupPlatform::Windows)
        .or_else(|| which_in_env("powershell.exe", env, AgentSetupPlatform::Windows))
        .or_else(|| which_in_env("powershell", env, AgentSetupPlatform::Windows))
}

fn find_linux_terminal(env: &BTreeMap<String, String>) -> Option<(&'static str, String)> {
    for candidate in [
        "x-terminal-emulator",
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "xterm",
    ] {
        if let Some(resolved) = which_in_env(candidate, env, AgentSetupPlatform::Linux) {
            return Some((candidate, resolved));
        }
    }
    None
}

fn resolve_home(home: Option<&Path>, env: &BTreeMap<String, String>) -> PathBuf {
    if let Some(h) = home {
        return h.to_path_buf();
    }
    for key in ["HOME", "USERPROFILE"] {
        if let Some(v) = env
            .get(key)
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return PathBuf::from(v);
        }
    }
    PathBuf::from(".")
}

fn shell_quote_posix(value: &str) -> String {
    if !value.is_empty()
        && value.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'/' | b'.' | b':' | b'@')
        })
    {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn kill_child_tree(child: &Arc<Mutex<Option<Child>>>, _platform: AgentSetupPlatform) {
    let pid = {
        let Ok(guard) = child.lock() else {
            return;
        };
        guard.as_ref().map(Child::id)
    };
    if let Some(pid) = pid {
        crate::process::terminate_process_tree(pid, Duration::from_millis(150));
    }
    if let Ok(mut guard) = child.lock() {
        if let Some(proc_ref) = guard.as_mut() {
            let _ = proc_ref.kill();
        }
    }
}

#[derive(Debug, Clone)]
pub struct LocalAgentEnvironmentInspector {
    platform: AgentSetupPlatform,
    home: Option<PathBuf>,
    env: Option<BTreeMap<String, String>>,
    version_timeout_secs: f64,
}

impl Default for LocalAgentEnvironmentInspector {
    fn default() -> Self {
        Self {
            platform: detect_platform(),
            home: None,
            env: None,
            version_timeout_secs: VERSION_PROBE_TIMEOUT_SECONDS,
        }
    }
}

impl LocalAgentEnvironmentInspector {
    pub fn with_overrides(
        platform: AgentSetupPlatform,
        home: Option<PathBuf>,
        env: Option<BTreeMap<String, String>>,
        version_timeout_secs: f64,
    ) -> Self {
        Self {
            platform,
            home,
            env,
            version_timeout_secs,
        }
    }

    fn effective_env(&self) -> BTreeMap<String, String> {
        self.env
            .clone()
            .unwrap_or_else(|| crate::shell_env::cached_hydrated_env().clone())
    }
}

impl AgentEnvironmentInspector for LocalAgentEnvironmentInspector {
    fn platform(&self) -> AgentSetupPlatform {
        self.platform
    }

    fn can_install(&self) -> bool {
        let env = self.effective_env();
        if self.platform == AgentSetupPlatform::Windows {
            return find_windows_powershell(&env).is_some();
        }
        which_in_env("curl", &env, self.platform).is_some()
            && (which_in_env("bash", &env, self.platform).is_some()
                || which_in_env("sh", &env, self.platform).is_some())
    }

    fn can_open_login_terminal(&self) -> bool {
        let env = self.effective_env();
        match self.platform {
            AgentSetupPlatform::Windows => {
                which_in_env("wt.exe", &env, self.platform).is_some()
                    || find_windows_powershell(&env).is_some()
                    || which_in_env("cmd.exe", &env, self.platform).is_some()
            }
            AgentSetupPlatform::Macos => which_in_env("open", &env, self.platform).is_some(),
            AgentSetupPlatform::Linux => {
                let has_display = env.get("DISPLAY").is_some_and(|v| !v.is_empty())
                    || env.get("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
                has_display && find_linux_terminal(&env).is_some()
            }
        }
    }

    fn build_guide(&self, runtime: AgentRuntime) -> AgentInstallGuide {
        build_install_guide(runtime, self.platform)
    }

    fn probe(&self, runtime: AgentRuntime, configured_path: &str) -> ProbeSnapshot {
        let env = self.effective_env();
        let home = resolve_home(self.home.as_deref(), &env);
        let probe = resolve_agent_executable(runtime, configured_path, self.platform, &home, &env);
        let version = if probe.status == AgentInstallStatus::Installed {
            probe.resolved_path.as_deref().and_then(|p| {
                probe_agent_version_for_runtime_with_env(
                    runtime,
                    p,
                    self.version_timeout_secs,
                    &env,
                )
            })
        } else {
            None
        };
        let prerequisites = check_prerequisites(runtime, self.platform, &env);
        ProbeSnapshot {
            runtime,
            status: probe.status,
            configured_path: probe.configured_path,
            resolved_path: probe.resolved_path,
            detected_default_path: probe.detected_default_path,
            version,
            prerequisites,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LocalAgentInstaller {
    platform: AgentSetupPlatform,
    env: Option<BTreeMap<String, String>>,
    temp_root: Option<PathBuf>,
}

impl Default for LocalAgentInstaller {
    fn default() -> Self {
        Self {
            platform: detect_platform(),
            env: None,
            temp_root: None,
        }
    }
}

impl LocalAgentInstaller {
    pub fn with_overrides(
        platform: AgentSetupPlatform,
        env: Option<BTreeMap<String, String>>,
        temp_root: Option<PathBuf>,
    ) -> Self {
        Self {
            platform,
            env,
            temp_root,
        }
    }

    fn effective_env(&self) -> BTreeMap<String, String> {
        self.env
            .clone()
            .unwrap_or_else(|| crate::shell_env::cached_hydrated_env().clone())
    }

    fn download_script_via_http(
        &self,
        url: &str,
        destination: &Path,
        https_proxy: &str,
        deadline: Instant,
        on_log: &(dyn Fn(&str) + Send + Sync),
        cancellation: &InstallCancellation,
    ) -> Option<InstallExecutionResult> {
        if cancellation.is_cancelled() {
            return Some(InstallExecutionResult {
                cancelled: true,
                error_code: Some("install_cancelled".to_string()),
                error_message: Some("Installation was cancelled".to_string()),
                ..Default::default()
            });
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Some(InstallExecutionResult {
                timed_out: true,
                error_code: Some("install_timeout".to_string()),
                error_message: Some(
                    "Installation timed out while downloading installer script".to_string(),
                ),
                ..Default::default()
            });
        };

        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                let msg = format!("Failed to initialize HTTP downloader runtime: {err}");
                on_log(&format!("[conflua] {msg}"));
                return Some(InstallExecutionResult {
                    error_code: Some("install_download_failed".to_string()),
                    error_message: Some(msg),
                    ..Default::default()
                });
            }
        };

        let request_timeout = remaining.min(Duration::from_secs(60));
        let mut builder = reqwest::Client::builder()
            .timeout(request_timeout)
            .user_agent(format!("conflua/{}", conflua_domain::VERSION));
        let proxy_trimmed = https_proxy.trim();
        if !proxy_trimmed.is_empty() {
            match reqwest::Proxy::all(proxy_trimmed) {
                Ok(proxy) => {
                    builder = builder.proxy(proxy);
                }
                Err(err) => {
                    let msg = format!("Invalid HTTPS_PROXY '{proxy_trimmed}': {err}");
                    on_log(&format!("[conflua] {msg}"));
                    return Some(InstallExecutionResult {
                        error_code: Some("install_download_failed".to_string()),
                        error_message: Some(msg),
                        ..Default::default()
                    });
                }
            }
        }
        let client = match builder.build() {
            Ok(c) => c,
            Err(err) => {
                let msg = format!("Failed to build HTTP downloader client: {err}");
                on_log(&format!("[conflua] {msg}"));
                return Some(InstallExecutionResult {
                    error_code: Some("install_download_failed".to_string()),
                    error_message: Some(msg),
                    ..Default::default()
                });
            }
        };

        let cancel_clone = cancellation.clone();
        let download_res: Result<Vec<u8>, InstallExecutionResult> = rt.block_on(async move {
            let mut resp = client.get(url).send().await.map_err(|err| {
                if err.is_timeout() {
                    InstallExecutionResult {
                        timed_out: true,
                        error_code: Some("install_timeout".to_string()),
                        error_message: Some(
                            "Installation timed out while downloading installer script".to_string(),
                        ),
                        ..Default::default()
                    }
                } else {
                    InstallExecutionResult {
                        error_code: Some("install_download_failed".to_string()),
                        error_message: Some(format!("Failed to download installer script: {err}")),
                        ..Default::default()
                    }
                }
            })?;
            if !resp.status().is_success() {
                return Err(InstallExecutionResult {
                    error_code: Some("install_download_failed".to_string()),
                    error_message: Some(format!(
                        "Failed to download installer script (HTTP {})",
                        resp.status().as_u16()
                    )),
                    ..Default::default()
                });
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(|err| InstallExecutionResult {
                error_code: Some("install_download_failed".to_string()),
                error_message: Some(format!("Failed to download installer script: {err}")),
                ..Default::default()
            })? {
                if cancel_clone.is_cancelled() {
                    return Err(InstallExecutionResult {
                        cancelled: true,
                        error_code: Some("install_cancelled".to_string()),
                        error_message: Some("Installation was cancelled".to_string()),
                        ..Default::default()
                    });
                }
                if Instant::now() >= deadline {
                    return Err(InstallExecutionResult {
                        timed_out: true,
                        error_code: Some("install_timeout".to_string()),
                        error_message: Some(
                            "Installation timed out while downloading installer script".to_string(),
                        ),
                        ..Default::default()
                    });
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(bytes)
        });

        match download_res {
            Ok(bytes) => {
                if cancellation.is_cancelled() {
                    return Some(InstallExecutionResult {
                        cancelled: true,
                        error_code: Some("install_cancelled".to_string()),
                        error_message: Some("Installation was cancelled".to_string()),
                        ..Default::default()
                    });
                }
                if let Err(err) = std::fs::write(destination, bytes) {
                    let msg = format!("Failed to write downloaded installer script: {err}");
                    on_log(&format!("[conflua] {msg}"));
                    return Some(InstallExecutionResult {
                        error_code: Some("install_download_failed".to_string()),
                        error_message: Some(msg),
                        ..Default::default()
                    });
                }
                None
            }
            Err(err_result) => {
                if !err_result.cancelled && !err_result.timed_out {
                    if let Some(ref msg) = err_result.error_message {
                        on_log(&format!("[conflua] {msg}"));
                    }
                }
                Some(err_result)
            }
        }
    }

    fn run_command_with_logs(
        &self,
        program: &str,
        args: &[&str],
        env: &BTreeMap<String, String>,
        deadline: Instant,
        on_log: &(dyn Fn(&str) + Send + Sync),
        cancellation: &InstallCancellation,
    ) -> InstallExecutionResult {
        if cancellation.is_cancelled() {
            return InstallExecutionResult {
                cancelled: true,
                error_code: Some("install_cancelled".to_string()),
                error_message: Some("Installation was cancelled".to_string()),
                ..Default::default()
            };
        }
        if Instant::now() >= deadline {
            return InstallExecutionResult {
                timed_out: true,
                error_code: Some("install_timeout".to_string()),
                error_message: Some("Installation timed out".to_string()),
                ..Default::default()
            };
        }

        let clean_env = crate::process::sanitize_host_terminal_env(env);
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::process::apply_clean_std_env(&mut cmd, &clean_env);
        crate::process::configure_process_group(&mut cmd);

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                return InstallExecutionResult {
                    error_code: Some("install_failed".to_string()),
                    error_message: Some(format!("Failed to start installer command: {err}")),
                    ..Default::default()
                };
            }
        };

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let timed_out = Arc::new(AtomicBool::new(false));
        let kill_target = Arc::clone(&child_arc);
        let platform = self.platform;
        let cancel_hook_id = cancellation.register(move || {
            kill_child_tree(&kill_target, platform);
        });

        let status = thread::scope(|scope| {
            let out_handle = stdout.map(|pipe| {
                scope.spawn(move || {
                    let reader = BufReader::new(pipe);
                    for line in reader.lines().map_while(Result::ok) {
                        on_log(&line);
                    }
                })
            });
            let err_handle = stderr.map(|pipe| {
                scope.spawn(move || {
                    let reader = BufReader::new(pipe);
                    for line in reader.lines().map_while(Result::ok) {
                        on_log(&line);
                    }
                })
            });

            let exit_status = loop {
                let poll = child_arc
                    .lock()
                    .ok()
                    .and_then(|mut g| g.as_mut().and_then(|c| c.try_wait().ok()));
                match poll {
                    Some(Some(st)) => break Some(st),
                    Some(None) => {
                        if cancellation.is_cancelled()
                            || (Instant::now() >= deadline
                                && !timed_out.swap(true, Ordering::SeqCst))
                        {
                            kill_child_tree(&child_arc, platform);
                        }
                        thread::sleep(Duration::from_millis(20));
                    }
                    None => break None,
                }
            };

            if let Some(handle) = out_handle {
                let _ = handle.join();
            }
            if let Some(handle) = err_handle {
                let _ = handle.join();
            }
            exit_status
        });
        cancellation.unregister(cancel_hook_id);
        let exit_code = status.and_then(|s| s.code());
        if cancellation.is_cancelled() {
            InstallExecutionResult {
                exit_code,
                cancelled: true,
                error_code: Some("install_cancelled".to_string()),
                error_message: Some("Installation was cancelled".to_string()),
                ..Default::default()
            }
        } else if timed_out.load(Ordering::SeqCst) {
            InstallExecutionResult {
                exit_code,
                timed_out: true,
                error_code: Some("install_timeout".to_string()),
                error_message: Some("Installation timed out".to_string()),
                ..Default::default()
            }
        } else {
            InstallExecutionResult {
                exit_code,
                ..Default::default()
            }
        }
    }
}

impl AgentInstallerRunner for LocalAgentInstaller {
    fn ensure_install_available(&self, runtime: AgentRuntime) -> Result<(), AgentSetupError> {
        let env = self.effective_env();
        let spec = get_platform_spec(runtime, self.platform);
        if self.platform == AgentSetupPlatform::Windows {
            if find_windows_powershell(&env).is_none() {
                return Err(AgentSetupError::InstallerUnavailable(
                    "PowerShell (pwsh or powershell.exe) was not found on this machine".to_string(),
                ));
            }
            return Ok(());
        }
        if which_in_env("curl", &env, self.platform).is_none() {
            return Err(AgentSetupError::InstallerUnavailable(
                "curl was not found on this machine".to_string(),
            ));
        }
        let shell_name = match spec.shell {
            super::types::AgentInstallShell::Bash => "bash",
            super::types::AgentInstallShell::Sh => "sh",
            super::types::AgentInstallShell::Powershell => "pwsh",
        };
        if which_in_env(shell_name, &env, self.platform).is_none() {
            return Err(AgentSetupError::InstallerUnavailable(format!(
                "Required shell '{shell_name}' was not found on this machine"
            )));
        }
        Ok(())
    }

    fn run_install(
        &self,
        runtime: AgentRuntime,
        https_proxy: &str,
        timeout_secs: f64,
        on_log: &(dyn Fn(&str) + Send + Sync),
        cancellation: &InstallCancellation,
    ) -> Result<InstallExecutionResult, AgentSetupError> {
        let spec = get_platform_spec(runtime, self.platform);
        if !spec.script_url.starts_with("https://") {
            return Err(AgentSetupError::InstallerUnavailable(
                "Invalid official installer script URL".to_string(),
            ));
        }
        self.ensure_install_available(runtime)?;

        let base_env = self.effective_env();
        let install_env = build_install_env(runtime, https_proxy, &base_env);
        let deadline = Instant::now() + Duration::from_secs_f64(timeout_secs.max(0.1));
        if cancellation.is_cancelled() {
            return Ok(InstallExecutionResult {
                cancelled: true,
                error_code: Some("install_cancelled".to_string()),
                error_message: Some("Installation was cancelled".to_string()),
                ..Default::default()
            });
        }

        let temp_base = self.temp_root.clone().unwrap_or_else(std::env::temp_dir);
        let run_dir = temp_base.join(format!(
            "conflua-agent-install-{}",
            super::types::new_uuid_v4()
        ));
        std::fs::create_dir_all(&run_dir)
            .map_err(|e| AgentSetupError::Failed(format!("Failed to create temp dir: {e}")))?;
        on_log(&format!(
            "[conflua] Downloading official installer from {}...",
            spec.source_domain
        ));
        if !https_proxy.trim().is_empty() {
            on_log(&format!(
                "[conflua] Using configured HTTPS_PROXY: {}",
                https_proxy.trim()
            ));
        }

        let result = if self.platform == AgentSetupPlatform::Windows {
            let downloaded = run_dir.join("install.ps1");
            let download_failure =
                if let Some(curl_exe) = which_in_env("curl.exe", &install_env, self.platform) {
                    let dl_res = self.run_command_with_logs(
                        &curl_exe,
                        &[
                            "-fsSL",
                            "--output",
                            &downloaded.to_string_lossy(),
                            spec.script_url,
                        ],
                        &install_env,
                        deadline,
                        on_log,
                        cancellation,
                    );
                    if dl_res.cancelled || dl_res.timed_out {
                        Some(dl_res)
                    } else if dl_res.exit_code != Some(0) {
                        let exit_label = dl_res
                            .exit_code
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "unknown".to_string());
                        Some(InstallExecutionResult {
                            exit_code: dl_res.exit_code,
                            error_code: Some("install_download_failed".to_string()),
                            error_message: Some(format!(
                                "Failed to download installer script (exit code {exit_label})"
                            )),
                            ..Default::default()
                        })
                    } else {
                        None
                    }
                } else {
                    self.download_script_via_http(
                        spec.script_url,
                        &downloaded,
                        https_proxy,
                        deadline,
                        on_log,
                        cancellation,
                    )
                };

            if let Some(err_res) = download_failure {
                err_res
            } else {
                let wrapper = run_dir.join("run_install.ps1");
                let _ = std::fs::write(&wrapper, build_windows_wrapper_script(&downloaded));
                let ps_exe = find_windows_powershell(&install_env).ok_or_else(|| {
                    AgentSetupError::InstallerUnavailable("PowerShell not found".into())
                })?;
                self.run_command_with_logs(
                    &ps_exe,
                    &[
                        "-NoProfile",
                        "-NonInteractive",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                        &wrapper.to_string_lossy(),
                    ],
                    &install_env,
                    deadline,
                    on_log,
                    cancellation,
                )
            }
        } else {
            let curl_exe = which_in_env("curl", &install_env, self.platform)
                .ok_or_else(|| AgentSetupError::InstallerUnavailable("curl not found".into()))?;
            let shell_name = match spec.shell {
                super::types::AgentInstallShell::Bash => "bash",
                _ => "sh",
            };
            let shell_exe =
                which_in_env(shell_name, &install_env, self.platform).ok_or_else(|| {
                    AgentSetupError::InstallerUnavailable(format!("Shell '{shell_name}' not found"))
                })?;
            let downloaded = run_dir.join("install.sh");
            let dl_res = self.run_command_with_logs(
                &curl_exe,
                &[
                    "-fsSL",
                    "--output",
                    &downloaded.to_string_lossy(),
                    spec.script_url,
                ],
                &install_env,
                deadline,
                on_log,
                cancellation,
            );
            if dl_res.cancelled || dl_res.timed_out || dl_res.exit_code != Some(0) {
                if !dl_res.cancelled && !dl_res.timed_out {
                    let exit_label = dl_res
                        .exit_code
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "unknown".to_string());
                    InstallExecutionResult {
                        exit_code: dl_res.exit_code,
                        error_code: Some("install_download_failed".to_string()),
                        error_message: Some(format!(
                            "Failed to download installer script (exit code {exit_label})"
                        )),
                        ..Default::default()
                    }
                } else {
                    dl_res
                }
            } else {
                on_log(&format!(
                    "[conflua] Running official installer via {shell_name}..."
                ));
                self.run_command_with_logs(
                    &shell_exe,
                    &[&downloaded.to_string_lossy()],
                    &install_env,
                    deadline,
                    on_log,
                    cancellation,
                )
            }
        };

        let _ = std::fs::remove_dir_all(&run_dir);
        Ok(result)
    }

    fn open_login_terminal(
        &self,
        runtime: AgentRuntime,
        resolved_path: &str,
        https_proxy: &str,
    ) -> Result<String, AgentSetupError> {
        let entry = get_catalog_entry(runtime);
        let base_env = self.effective_env();
        let env = build_proxy_env(https_proxy, &base_env);
        let script_dir = self.temp_root.clone().unwrap_or_else(std::env::temp_dir);
        let _ = std::fs::create_dir_all(&script_dir);

        match self.platform {
            AgentSetupPlatform::Windows => {
                let script_path =
                    script_dir.join(format!("conflua-login-{}.ps1", runtime.as_str()));
                let content =
                    build_windows_login_script(resolved_path, entry.login_args, https_proxy);
                std::fs::write(&script_path, content).map_err(|e| {
                    AgentSetupError::LoginTerminalUnavailable(format!("Cannot write script: {e}"))
                })?;
                if let (Some(wt), Some(ps)) = (
                    which_in_env("wt.exe", &env, self.platform),
                    find_windows_powershell(&env),
                ) {
                    let mut cmd = Command::new(wt);
                    cmd.args([
                        "new-tab",
                        "--",
                        &ps,
                        "-NoExit",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                    ])
                    .arg(&script_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                    crate::process::apply_clean_std_env(&mut cmd, &env);
                    cmd.spawn().map_err(|e| {
                        AgentSetupError::LoginTerminalUnavailable(format!(
                            "Failed to launch Windows Terminal: {e}"
                        ))
                    })?;
                    return Ok(entry.login_command.to_string());
                }
                if let Some(ps) = find_windows_powershell(&env) {
                    let mut cmd = Command::new(ps);
                    cmd.args(["-NoExit", "-ExecutionPolicy", "Bypass", "-File"])
                        .arg(&script_path)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null());
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
                    }
                    crate::process::apply_clean_std_env(&mut cmd, &env);
                    cmd.spawn().map_err(|e| {
                        AgentSetupError::LoginTerminalUnavailable(format!(
                            "Failed to launch PowerShell login terminal: {e}"
                        ))
                    })?;
                    return Ok(entry.login_command.to_string());
                }
                if let Some(cmd_exe) = which_in_env("cmd.exe", &env, self.platform) {
                    let mut cmd = Command::new(cmd_exe);
                    cmd.arg("/k")
                        .arg(resolved_path)
                        .args(entry.login_args)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null());
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
                    }
                    crate::process::apply_clean_std_env(&mut cmd, &env);
                    cmd.spawn().map_err(|e| {
                        AgentSetupError::LoginTerminalUnavailable(format!(
                            "Failed to launch cmd.exe login terminal: {e}"
                        ))
                    })?;
                    return Ok(entry.login_command.to_string());
                }
                Err(AgentSetupError::LoginTerminalUnavailable(
                    "No supported Windows terminal was found".to_string(),
                ))
            }
            AgentSetupPlatform::Macos => {
                let open_exe = which_in_env("open", &env, self.platform).ok_or_else(|| {
                    AgentSetupError::LoginTerminalUnavailable(
                        "macOS 'open' command was not found".to_string(),
                    )
                })?;
                let script_path =
                    script_dir.join(format!("conflua-login-{}.command", runtime.as_str()));
                let mut lines = vec!["#!/bin/sh".to_string()];
                if !https_proxy.trim().is_empty() {
                    let q = shell_quote_posix(https_proxy.trim());
                    lines.push(format!("export HTTPS_PROXY={q}"));
                    lines.push(format!("export https_proxy={q}"));
                    lines.push(format!("export HTTP_PROXY={q}"));
                    lines.push(format!("export http_proxy={q}"));
                }
                let mut parts = vec![shell_quote_posix(resolved_path)];
                for arg in entry.login_args {
                    parts.push(shell_quote_posix(arg));
                }
                lines.push(parts.join(" "));
                lines.push("exec \"${SHELL:-/bin/zsh}\" -l".to_string());
                std::fs::write(&script_path, format!("{}\n", lines.join("\n"))).map_err(|e| {
                    AgentSetupError::LoginTerminalUnavailable(format!("Cannot write script: {e}"))
                })?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &script_path,
                        std::fs::Permissions::from_mode(0o700),
                    );
                }
                let mut cmd = Command::new(open_exe);
                cmd.args(["-a", "Terminal"])
                    .arg(&script_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                crate::process::apply_clean_std_env(&mut cmd, &env);
                cmd.spawn().map_err(|e| {
                    AgentSetupError::LoginTerminalUnavailable(format!(
                        "Failed to launch macOS Terminal: {e}"
                    ))
                })?;
                Ok(entry.login_command.to_string())
            }
            AgentSetupPlatform::Linux => {
                let has_display = env.get("DISPLAY").is_some_and(|v| !v.is_empty())
                    || env.get("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
                if !has_display {
                    return Err(AgentSetupError::LoginTerminalUnavailable(
                        "No graphical desktop session detected for opening a login terminal"
                            .to_string(),
                    ));
                }
                let (name, term_exe) = find_linux_terminal(&env).ok_or_else(|| {
                    AgentSetupError::LoginTerminalUnavailable(
                        "No supported Linux terminal emulator was found".to_string(),
                    )
                })?;
                let mut parts = vec![shell_quote_posix(resolved_path)];
                for arg in entry.login_args {
                    parts.push(shell_quote_posix(arg));
                }
                let shell_cmd = format!("{}; exec \"${{SHELL:-/bin/sh}}\"", parts.join(" "));
                let flag = match name {
                    "gnome-terminal" => "--",
                    "xfce4-terminal" => "-x",
                    _ => "-e",
                };
                let mut cmd = Command::new(term_exe);
                cmd.args([flag, "sh", "-c", &shell_cmd])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                crate::process::apply_clean_std_env(&mut cmd, &env);
                cmd.spawn().map_err(|e| {
                    AgentSetupError::LoginTerminalUnavailable(format!(
                        "Failed to launch Linux terminal '{name}': {e}"
                    ))
                })?;
                Ok(entry.login_command.to_string())
            }
        }
    }
}

#[cfg(test)]
mod env_tests {
    use super::*;

    #[test]
    fn build_install_and_proxy_env_strip_host_orca_terminal_vars() {
        let mut base = BTreeMap::new();
        base.insert("PATH".into(), "/usr/local/bin:/usr/bin".into());
        base.insert("ORCA".into(), "keep-exact".into());
        base.insert("MY_ORCA_VAR".into(), "keep-non-prefix".into());
        base.insert("ORCA_PANE_KEY".into(), "pane-1".into());
        base.insert("orca_tab_id".into(), "tab-2".into());
        base.insert("TERM_PROGRAM".into(), "Orca".into());
        base.insert("TERM_PROGRAM_VERSION".into(), "1.4.0".into());

        let install_env = build_install_env(AgentRuntime::Claude, "http://127.0.0.1:7890", &base);
        assert_eq!(
            install_env.get("PATH").map(String::as_str),
            Some("/usr/local/bin:/usr/bin")
        );
        assert_eq!(
            install_env.get("ORCA").map(String::as_str),
            Some("keep-exact")
        );
        assert_eq!(
            install_env.get("MY_ORCA_VAR").map(String::as_str),
            Some("keep-non-prefix")
        );
        assert_eq!(
            install_env.get("HTTPS_PROXY").map(String::as_str),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(install_env.get("NO_COLOR").map(String::as_str), Some("1"));
        assert!(!install_env.contains_key("ORCA_PANE_KEY"));
        assert!(!install_env.contains_key("orca_tab_id"));
        assert!(!install_env.contains_key("TERM_PROGRAM"));
        assert!(!install_env.contains_key("TERM_PROGRAM_VERSION"));

        let mut non_orca = BTreeMap::new();
        non_orca.insert("PATH".into(), "/usr/bin".into());
        non_orca.insert("ORCA_AGENT_PANE".into(), "1".into());
        non_orca.insert("TERM_PROGRAM".into(), "WezTerm".into());
        non_orca.insert("TERM_PROGRAM_VERSION".into(), "2026".into());

        let proxy_env = build_proxy_env("", &non_orca);
        assert!(!proxy_env.contains_key("ORCA_AGENT_PANE"));
        assert_eq!(
            proxy_env.get("TERM_PROGRAM").map(String::as_str),
            Some("WezTerm")
        );
        assert_eq!(
            proxy_env.get("TERM_PROGRAM_VERSION").map(String::as_str),
            Some("2026")
        );
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn run_command_with_logs_strips_orca_vars_from_child_process() {
        let installer = LocalAgentInstaller::default();
        let mut env = BTreeMap::new();
        env.insert("PATH".into(), "/usr/bin:/bin".into());
        env.insert("ORCA_PANE_KEY".into(), "pane-secret".into());
        env.insert("TERM_PROGRAM".into(), "Orca".into());
        env.insert("CONFLUA_KEEP_LOG_TEST".into(), "ok".into());
        let cancel = InstallCancellation::new();
        let logged = Arc::new(Mutex::new(Vec::<String>::new()));
        let logged_cb = Arc::clone(&logged);

        let result = installer.run_command_with_logs(
            "/usr/bin/env",
            &[],
            &env,
            Instant::now() + Duration::from_secs(5),
            &move |line| {
                if let Ok(mut list) = logged_cb.lock() {
                    list.push(line.to_string());
                }
            },
            &cancel,
        );
        assert_eq!(result.exit_code, Some(0));
        let lines = logged.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l == "CONFLUA_KEEP_LOG_TEST=ok"));
        assert!(!lines.iter().any(|l| l.starts_with("ORCA_PANE_KEY=")));
        assert!(!lines.iter().any(|l| l.starts_with("TERM_PROGRAM=")));
    }

    #[test]
    fn run_command_with_logs_streams_immediately_times_out_and_kills_process_tree() {
        let installer = LocalAgentInstaller::default();
        let mut env = BTreeMap::new();
        env.insert("PATH".into(), "/usr/bin:/bin".into());
        let cancel = InstallCancellation::new();
        let logged = Arc::new(Mutex::new(Vec::<String>::new()));
        let logged_cb = Arc::clone(&logged);
        let grandchild_pid = Arc::new(Mutex::new(None::<u32>));
        let pid_cb = Arc::clone(&grandchild_pid);

        let started = Instant::now();
        let result = installer.run_command_with_logs(
            "/bin/sh",
            &["-c", "sleep 60 & echo $!; echo stream-ok; wait"],
            &env,
            started + Duration::from_millis(200),
            &move |line| {
                if let Ok(p) = line.trim().parse::<u32>() {
                    if let Ok(mut slot) = pid_cb.lock() {
                        *slot = Some(p);
                    }
                }
                if let Ok(mut list) = logged_cb.lock() {
                    list.push(line.to_string());
                }
            },
            &cancel,
        );
        let elapsed = started.elapsed();
        assert!(result.timed_out, "expected timeout result, got {result:?}");
        assert!(
            elapsed < Duration::from_secs(3),
            "timeout must not block; elapsed={elapsed:?}"
        );
        let lines = logged.lock().unwrap().clone();
        assert!(
            lines.iter().any(|l| l == "stream-ok"),
            "expected streamed log line before timeout, got {lines:?}"
        );
        let spawned_pid = *grandchild_pid.lock().unwrap();
        if let Some(pid) = spawned_pid {
            let mut dead = false;
            for _ in 0..20 {
                if !crate::process::is_process_alive(pid) {
                    dead = true;
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
            assert!(dead, "grandchild pid {pid} must be terminated on timeout");
        }
    }
}
