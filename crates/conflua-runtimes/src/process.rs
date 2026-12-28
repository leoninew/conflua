use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use tokio::process::Child;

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
    cmd.args(["/T", "/F", "/PID", &pid.to_string()]);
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

/// Build a child process environment map hydrated with the login shell environment and merged with optional overrides.
pub fn child_environment(overrides: Option<&BTreeMap<String, String>>) -> BTreeMap<String, String> {
    let mut env = crate::shell_env::cached_hydrated_env().clone();
    if let Some(extra) = overrides {
        for (k, v) in extra {
            env.insert(k.clone(), v.clone());
        }
    }
    env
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
}
