use std::collections::BTreeMap;
use std::process::Command;
#[cfg(windows)]
use std::process::Stdio;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use tokio::process::Child;

pub use conflua_domain::host_env::sanitize_host_terminal_env;

/// Replace a `std::process::Command`'s entire environment with a sanitized `env` map.
///
/// Using `.env_clear()` prevents inherited host terminal variables (such as `ORCA_*`)
/// from leaking into child processes when keys are omitted from `env`.
pub fn apply_clean_std_env(cmd: &mut Command, env: &BTreeMap<String, String>) {
    cmd.env_clear().envs(env);
}

/// Replace a `tokio::process::Command`'s entire environment with a sanitized `env` map.
pub fn apply_clean_tokio_env(cmd: &mut tokio::process::Command, env: &BTreeMap<String, String>) {
    cmd.env_clear().envs(env);
}

/// Configure a `std::process::Command` so it leads its own process group (Unix)
/// or runs without a visible console window (Windows).
pub fn configure_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
}

/// Configure a `tokio::process::Command` so it leads its own process group (Unix)
/// or runs without a visible console window (Windows).
pub fn configure_tokio_process_group(cmd: &mut tokio::process::Command) {
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
}

/// Check whether a process (or its group leader) is still alive.
#[cfg(unix)]
pub fn is_process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: signal 0 checks existence without delivering a signal.
    let rc = unsafe { kill(pid as i32, 0) };
    if rc == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(1)
}

#[cfg(windows)]
pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const STILL_ACTIVE: u32 = 259;

    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn GetExitCodeProcess(handle: isize, exit_code: *mut u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
        fn GetLastError() -> u32;
    }

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut exit_code: u32 = 0;
        let ok = GetExitCodeProcess(handle, &mut exit_code);
        let _ = CloseHandle(handle);
        ok != 0 && exit_code == STILL_ACTIVE
    }
}

#[cfg(not(any(unix, windows)))]
pub fn is_process_alive(pid: u32) -> bool {
    pid > 0
}

/// Terminate an entire process group (Unix `killpg`: SIGTERM -> grace -> SIGKILL)
/// or process tree (Windows `taskkill /T /F /PID`).
#[cfg(unix)]
pub fn terminate_process_tree(pid: u32, grace: Duration) {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    const SIGTERM: i32 = 15;
    const SIGKILL: i32 = 9;
    if pid == 0 || pid > i32::MAX as u32 {
        return;
    }
    let pgid = -(pid as i32);
    // SAFETY: `pid` was spawned with `process_group(0)` so `-pid` targets its own group.
    unsafe {
        let _ = kill(pgid, SIGTERM);
    }
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        if !is_process_group_alive(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    unsafe {
        let _ = kill(pgid, SIGKILL);
    }
}

#[cfg(unix)]
fn is_process_group_alive(pgid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if pgid == 0 || pgid > i32::MAX as u32 {
        return false;
    }
    let rc = unsafe { kill(-(pgid as i32), 0) };
    if rc == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(1)
}

#[cfg(windows)]
pub fn terminate_process_tree(pid: u32, _grace: Duration) {
    if pid == 0 {
        return;
    }
    let mut cmd = Command::new("taskkill");
    cmd.args(["/T", "/F", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    configure_process_group(&mut cmd);
    let _ = cmd.status();
}

#[cfg(not(any(unix, windows)))]
pub fn terminate_process_tree(_pid: u32, _grace: Duration) {}

/// RAII guard for a Tokio child process that tears down the whole process tree on drop.
pub struct ManagedProcess {
    child: Option<Child>,
    pid: Option<u32>,
    grace: Duration,
}

impl ManagedProcess {
    pub fn new(child: Child, grace: Duration) -> Self {
        let pid = child.id();
        Self {
            child: Some(child),
            pid,
            grace,
        }
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn child_mut(&mut self) -> Option<&mut Child> {
        self.child.as_mut()
    }

    pub async fn shutdown(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        if let Some(pid) = self.pid.take() {
            let grace = self.grace;
            if child.try_wait().ok().flatten().is_none() {
                let _ =
                    tokio::task::spawn_blocking(move || terminate_process_tree(pid, grace)).await;
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    }
}

impl Drop for ManagedProcess {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            if let Some(pid) = self.pid.take() {
                if child.try_wait().ok().flatten().is_none() {
                    terminate_process_tree(pid, Duration::from_millis(50));
                }
            }
            let _ = child.start_kill();
        }
    }
}

/// Build HTTPS proxy override environment variables for child agent processes.
pub fn https_proxy_overrides(https_proxy: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let trimmed = https_proxy.trim();
    if trimmed.is_empty() {
        return out;
    }
    out.insert("HTTPS_PROXY".to_string(), trimmed.to_string());
    out.insert("https_proxy".to_string(), trimmed.to_string());
    out
}

/// Build a child process environment from `base_env`, stripping host Orca terminal
/// variables before merging optional `overrides`.
pub fn build_child_environment(
    base_env: &BTreeMap<String, String>,
    overrides: Option<&BTreeMap<String, String>>,
) -> BTreeMap<String, String> {
    let mut env = sanitize_host_terminal_env(base_env);
    if let Some(extra) = overrides {
        for (k, v) in extra {
            env.insert(k.clone(), v.clone());
        }
    }
    env
}

/// Build a child process environment map hydrated with the login shell environment,
/// sanitized against host Orca terminal variables, and merged with optional overrides.
pub fn child_environment(overrides: Option<&BTreeMap<String, String>>) -> BTreeMap<String, String> {
    build_child_environment(crate::shell_env::cached_hydrated_env(), overrides)
}

/// Resolve an agent executable against the hydrated `PATH` and platform fallback locations.
pub fn resolve_executable_in_env(
    program: &str,
    runtime: Option<conflua_domain::models::AgentRuntime>,
    env: &BTreeMap<String, String>,
) -> String {
    let trimmed = program.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let platform = crate::agent_setup::detect_platform();
    if let Some(found) = crate::agent_setup::which_in_env(trimmed, env, platform) {
        return found;
    }
    if let Some(rt) = runtime {
        if let Some(found) = crate::agent_setup::fallback_agent_executable(
            rt,
            Some(trimmed),
            Some(platform),
            None,
            Some(env),
        ) {
            return found;
        }
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn managed_process_terminates_spawned_child_tree() {
        let mut cmd = tokio::process::Command::new("/bin/sh");
        cmd.args(["-c", "sleep 60 & echo $!; wait"]);
        cmd.stdout(std::process::Stdio::piped());
        configure_tokio_process_group(&mut cmd);

        let mut child = cmd.spawn().expect("spawn shell");
        let stdout = child.stdout.take().expect("stdout");
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .await
            .expect("read grandchild pid");
        let grandchild_pid: u32 = line.trim().parse().expect("valid pid");
        assert!(is_process_alive(grandchild_pid));

        let mut managed = ManagedProcess::new(child, Duration::from_millis(200));
        managed.shutdown().await;

        // Give OS scheduler a brief moment to reap the killed grandchild.
        let mut dead = false;
        for _ in 0..20 {
            if !is_process_alive(grandchild_pid) {
                dead = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(dead, "grandchild pid {grandchild_pid} should be terminated");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn managed_process_terminates_spawned_child_tree_on_windows() {
        let mut cmd = tokio::process::Command::new("powershell.exe");
        cmd.args([
            "-NoLogo",
            "-NonInteractive",
            "-NoProfile",
            "-Command",
            "$p = Start-Process -FilePath 'ping.exe' -ArgumentList '-n','30','127.0.0.1' -WindowStyle Hidden -PassThru; Write-Output $p.Id; Start-Sleep -Seconds 30",
        ]);
        cmd.stdin(std::process::Stdio::null());
        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::null());
        cmd.kill_on_drop(true);
        configure_tokio_process_group(&mut cmd);

        let mut child = cmd.spawn().expect("spawn powershell");
        let stdout = child.stdout.take().expect("stdout");
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut line = String::new();
        tokio::time::timeout(
            Duration::from_secs(10),
            BufReader::new(stdout).read_line(&mut line),
        )
        .await
        .expect("read grandchild pid timeout")
        .expect("read grandchild pid");
        let grandchild_pid: u32 = line.trim().parse().expect("valid grandchild pid");
        assert!(is_process_alive(grandchild_pid));

        let mut managed = ManagedProcess::new(child, Duration::from_millis(200));
        managed.shutdown().await;

        let mut dead = false;
        for _ in 0..40 {
            if !is_process_alive(grandchild_pid) {
                dead = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            dead,
            "Windows grandchild pid {grandchild_pid} should be terminated by taskkill /T /F"
        );
    }

    #[test]
    fn https_proxy_overrides_sets_both_cases() {
        assert!(https_proxy_overrides("   ").is_empty());
        let map = https_proxy_overrides("http://127.0.0.1:7890");
        assert_eq!(
            map.get("HTTPS_PROXY").map(String::as_str),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            map.get("https_proxy").map(String::as_str),
            Some("http://127.0.0.1:7890")
        );
    }

    #[test]
    fn build_child_environment_strips_host_orca_env_and_applies_overrides() {
        let mut base = BTreeMap::new();
        base.insert("PATH".into(), "/usr/local/bin:/usr/bin".into());
        base.insert("CONFLUA_URL".into(), "http://127.0.0.1:9081".into());
        base.insert("ORCA".into(), "keep-exact".into());
        base.insert("MY_ORCA_VAR".into(), "keep-non-prefix".into());
        base.insert("ORCA_PANE_KEY".into(), "pane-1".into());
        base.insert("orca_agent_hook_port".into(), "4321".into());
        base.insert("TERM_PROGRAM".into(), "Orca".into());
        base.insert("TERM_PROGRAM_VERSION".into(), "1.2.3".into());

        let mut overrides = BTreeMap::new();
        overrides.insert("HTTPS_PROXY".into(), "http://127.0.0.1:7890".into());
        overrides.insert("CONFLUA_SESSION_ID".into(), "sess-1".into());

        let clean = build_child_environment(&base, Some(&overrides));
        assert_eq!(
            clean.get("PATH").map(String::as_str),
            Some("/usr/local/bin:/usr/bin")
        );
        assert_eq!(
            clean.get("CONFLUA_URL").map(String::as_str),
            Some("http://127.0.0.1:9081")
        );
        assert_eq!(clean.get("ORCA").map(String::as_str), Some("keep-exact"));
        assert_eq!(
            clean.get("MY_ORCA_VAR").map(String::as_str),
            Some("keep-non-prefix")
        );
        assert_eq!(
            clean.get("HTTPS_PROXY").map(String::as_str),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            clean.get("CONFLUA_SESSION_ID").map(String::as_str),
            Some("sess-1")
        );
        assert!(!clean.contains_key("ORCA_PANE_KEY"));
        assert!(!clean.contains_key("orca_agent_hook_port"));
        assert!(!clean.contains_key("TERM_PROGRAM"));
        assert!(!clean.contains_key("TERM_PROGRAM_VERSION"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn apply_clean_tokio_env_clears_omitted_inherited_vars() {
        let mut clean = BTreeMap::new();
        clean.insert("PATH".into(), "/usr/bin:/bin".into());
        clean.insert("CONFLUA_EXACT_ENV".into(), "ok".into());

        let mut cmd = tokio::process::Command::new("/usr/bin/env");
        // Seed a key before clearing to simulate an inherited parent variable.
        cmd.env("ORCA_PANE_KEY", "should-be-cleared");
        apply_clean_tokio_env(&mut cmd, &clean);
        let output = cmd.output().await.expect("run /usr/bin/env");
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.lines().any(|line| line == "CONFLUA_EXACT_ENV=ok"));
        assert!(!stdout
            .lines()
            .any(|line| line.starts_with("ORCA_PANE_KEY=")));
    }
}
