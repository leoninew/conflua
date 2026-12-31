use crate::security::is_loopback_host;
use crate::window_state::write_json_atomic;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;
use thiserror::Error;
use url::Url;

pub const LOCK_FILENAME: &str = "desktop.lock";
pub const RUNTIME_FILENAME: &str = "runtime.json";
pub const DESKTOP_EXITED_FILENAME: &str = "desktop-exited";
pub const ACTIVATION_TOKEN_HEADER: &str = "X-Conflua-Activation-Token";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEndpoint {
    pub pid: u32,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_token: Option<String>,
}

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("Another Conflua desktop instance is already running{}", .url.as_deref().map(|u| format!(" at {u}")).unwrap_or_default())]
    AlreadyRunning { url: Option<String> },
    #[error("Desktop runtime I/O error: {0}")]
    Io(#[from] io::Error),
}

/// Return whether `pid` identifies a currently running OS process.
#[cfg(unix)]
pub fn is_process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: signal 0 checks process existence/permission without delivering a signal.
    let rc = unsafe { kill(pid as i32, 0) };
    if rc == 0 {
        return true;
    }
    // EPERM (1 on macOS and Linux) indicates the process exists but belongs to another user.
    io::Error::last_os_error().raw_os_error() == Some(1)
}

/// Return whether `pid` identifies a currently running OS process (Win32 `OpenProcess` seam).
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

    // SAFETY: Standard Win32 process query with deterministic handle cleanup.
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

fn open_lock_file(path: &Path, create: bool) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(create);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

/// Advisory single-instance OS file lock scoped to one Conflua user root.
pub struct DesktopInstanceLock {
    user_root: PathBuf,
    path: PathBuf,
    file: Option<File>,
}

impl DesktopInstanceLock {
    pub fn new(user_root: impl AsRef<Path>) -> Self {
        let root = user_root.as_ref().to_path_buf();
        let path = root.join(LOCK_FILENAME);
        Self {
            user_root: root,
            path,
            file: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_acquired(&self) -> bool {
        self.file.is_some()
    }

    pub fn acquire(&mut self) -> Result<(), RuntimeError> {
        if self.file.is_some() {
            return Ok(());
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = open_lock_file(&self.path, true)?;
        match file.try_lock() {
            Ok(()) => {
                self.file = Some(file);
                Ok(())
            }
            Err(TryLockError::WouldBlock) => Err(RuntimeError::AlreadyRunning {
                url: read_runtime_endpoint(&self.user_root),
            }),
            Err(TryLockError::Error(err)) => Err(RuntimeError::Io(err)),
        }
    }

    pub fn release(&mut self) {
        if let Some(file) = self.file.take() {
            let _ = file.unlock();
            drop(file);
        }
    }
}

impl Drop for DesktopInstanceLock {
    fn drop(&mut self) {
        self.release();
    }
}

/// Return whether a live Conflua desktop instance currently holds `desktop.lock`.
pub fn is_desktop_lock_held(user_root: &Path) -> bool {
    let path = user_root.join(LOCK_FILENAME);
    if !path.is_file() {
        return false;
    }
    let Ok(file) = open_lock_file(&path, false) else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(_)) => false,
    }
}

/// Atomically publish the active desktop server URL, owner PID, and optional activation token.
pub fn write_runtime_endpoint(
    user_root: &Path,
    url: &str,
    pid: Option<u32>,
    activation_token: Option<&str>,
) -> io::Result<PathBuf> {
    let target = user_root.join(RUNTIME_FILENAME);
    let record = RuntimeEndpoint {
        pid: pid.unwrap_or_else(std::process::id),
        url: url.trim_end_matches('/').to_string(),
        activation_token: activation_token
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
    };
    write_json_atomic(&target, ".runtime-", &record)?;
    Ok(target)
}

/// Remove `runtime.json` if it still belongs to the specified process.
pub fn clear_runtime_endpoint(user_root: &Path, pid: Option<u32>) {
    let target = user_root.join(RUNTIME_FILENAME);
    let expected_pid = pid.unwrap_or_else(std::process::id);
    let Ok(raw) = fs::read_to_string(&target) else {
        return;
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    let file_pid = map
        .get("pid")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    if file_pid == Some(expected_pid) {
        let _ = fs::remove_file(&target);
    }
}

/// Write the `desktop-exited` marker file indicating a clean desktop exit.
pub fn write_desktop_exited_marker(user_root: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(user_root)?;
    let target = user_root.join(DESKTOP_EXITED_FILENAME);
    fs::write(&target, b"exited\n")?;
    Ok(target)
}

/// Remove the `desktop-exited` marker file if present.
pub fn clear_desktop_exited_marker(user_root: &Path) -> bool {
    let target = user_root.join(DESKTOP_EXITED_FILENAME);
    if target.exists() {
        fs::remove_file(&target).is_ok()
    } else {
        false
    }
}

/// Return whether a desktop instance previously ran under `user_root` and has exited.
pub fn is_desktop_exited(user_root: &Path) -> bool {
    if read_runtime_endpoint(user_root).is_some() {
        return false;
    }
    if user_root.join(DESKTOP_EXITED_FILENAME).is_file() {
        return true;
    }
    if !user_root.join(LOCK_FILENAME).is_file() {
        return false;
    }
    !is_desktop_lock_held(user_root)
}

/// Return active desktop endpoint metadata if `runtime.json` references a live PID.
pub fn read_runtime_endpoint_info(user_root: &Path) -> Option<RuntimeEndpoint> {
    let target = user_root.join(RUNTIME_FILENAME);
    let raw = fs::read_to_string(&target).ok()?;
    let Value::Object(map) = serde_json::from_str::<Value>(&raw).ok()? else {
        return None;
    };
    let pid_val = map.get("pid")?;
    if pid_val.is_boolean() {
        return None;
    }
    let pid = pid_val.as_u64().and_then(|v| u32::try_from(v).ok())?;
    if !is_process_alive(pid) {
        return None;
    }
    let normalized = map.get("url")?.as_str()?.trim().trim_end_matches('/');
    if !normalized.starts_with("http://") && !normalized.starts_with("https://") {
        return None;
    }
    let activation_token = map
        .get("activationToken")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    Some(RuntimeEndpoint {
        pid,
        url: normalized.to_string(),
        activation_token,
    })
}

/// Return the active desktop base URL if `runtime.json` references a live PID.
pub fn read_runtime_endpoint(user_root: &Path) -> Option<String> {
    read_runtime_endpoint_info(user_root).map(|info| info.url)
}

pub fn is_loopback_http_url(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if !is_loopback_host(host) {
        return false;
    }
    match parsed.port() {
        Some(port) => port >= 1,
        None => true,
    }
}

/// Request an already-running local desktop instance to restore and focus its window.
pub async fn request_existing_instance_activation(user_root: &Path, timeout: Duration) -> bool {
    let Some(info) = read_runtime_endpoint_info(user_root) else {
        return false;
    };
    let Some(token) = info.activation_token else {
        return false;
    };
    if !is_loopback_http_url(&info.url) {
        return false;
    }
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return false;
    };
    let endpoint = format!("{}/local/desktop/activate", info.url);
    match client
        .post(&endpoint)
        .header(ACTIVATION_TOKEN_HEADER, token)
        .header(reqwest::header::CONTENT_LENGTH, "0")
        .send()
        .await
    {
        Ok(resp) => resp.status().as_u16() == 200,
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn process_alive_detects_self_and_rejects_zero() {
        assert!(!is_process_alive(0));
        assert!(is_process_alive(std::process::id()));
    }

    #[test]
    fn single_instance_lock_blocks_second_acquire_and_releases() {
        let tmp = TempDir::new().expect("tempdir");
        let mut lock1 = DesktopInstanceLock::new(tmp.path());
        lock1.acquire().expect("first acquire");
        assert!(lock1.is_acquired());
        assert!(is_desktop_lock_held(tmp.path()));

        let mut lock2 = DesktopInstanceLock::new(tmp.path());
        assert!(matches!(
            lock2.acquire(),
            Err(RuntimeError::AlreadyRunning { .. })
        ));

        lock1.release();
        assert!(!is_desktop_lock_held(tmp.path()));
        assert!(is_desktop_exited(tmp.path()));

        lock2.acquire().expect("acquire after release");
        assert!(lock2.is_acquired());
    }

    #[test]
    fn runtime_endpoint_write_read_clear_and_exit_marker() {
        let tmp = TempDir::new().expect("tempdir");
        let pid = std::process::id();
        write_runtime_endpoint(
            tmp.path(),
            "http://127.0.0.1:4321/",
            Some(pid),
            Some("tok123"),
        )
        .expect("write runtime");
        let info = read_runtime_endpoint_info(tmp.path()).expect("read runtime");
        assert_eq!(info.pid, pid);
        assert_eq!(info.url, "http://127.0.0.1:4321");
        assert_eq!(info.activation_token.as_deref(), Some("tok123"));
        assert!(!is_desktop_exited(tmp.path()));

        // Clearing with wrong pid must not remove the file.
        clear_runtime_endpoint(tmp.path(), Some(pid.saturating_add(999_999)));
        assert!(read_runtime_endpoint(tmp.path()).is_some());

        clear_runtime_endpoint(tmp.path(), Some(pid));
        assert!(read_runtime_endpoint(tmp.path()).is_none());

        write_desktop_exited_marker(tmp.path()).expect("write exited");
        assert!(is_desktop_exited(tmp.path()));
        assert!(clear_desktop_exited_marker(tmp.path()));
        assert!(!is_desktop_exited(tmp.path()));
    }

    #[tokio::test]
    async fn activation_request_hits_loopback_server_with_header() {
        let tmp = TempDir::new().expect("tempdir");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).await.expect("read");
            let req = String::from_utf8_lossy(&buf[..n]);
            let ok = req.starts_with("POST /local/desktop/activate ")
                && req
                    .to_ascii_lowercase()
                    .contains("x-conflua-activation-token: act-secret");
            let resp = if ok {
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
            } else {
                "HTTP/1.1 403 Forbidden\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbad"
            };
            sock.write_all(resp.as_bytes()).await.expect("write");
        });

        write_runtime_endpoint(
            tmp.path(),
            &format!("http://127.0.0.1:{}", addr.port()),
            Some(std::process::id()),
            Some("act-secret"),
        )
        .expect("write");

        let activated =
            request_existing_instance_activation(tmp.path(), Duration::from_secs(2)).await;
        assert!(activated);
        server.await.expect("server task");
    }
}
