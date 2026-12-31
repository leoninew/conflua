pub mod agy;
pub mod codex;
pub mod worktree;

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use conflua_domain::config::default_user_data_root;
use conflua_domain::host_env::collect_stripped_host_terminal_env_keys;
use conflua_domain::preferences::StoredPreferences;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use uuid::Uuid;

use crate::client::ConfluaClientError;

pub(crate) const DEFAULT_LOCAL_TIMEOUT: Duration = Duration::from_secs(30);
const CHILD_WAIT_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) fn validate_existing_dir(
    cwd: &str,
    error_code: &str,
) -> Result<PathBuf, ConfluaClientError> {
    let resolved = std::fs::canonicalize(cwd)
        .map_err(|_| ConfluaClientError::new(2, error_code, "工作目录必须是本机已存在的目录"))?;
    if !resolved.is_dir() {
        return Err(ConfluaClientError::new(
            2,
            error_code,
            "工作目录必须是本机已存在的目录",
        ));
    }
    Ok(resolved)
}

pub(crate) fn normalize_workspace_path(raw: &str) -> String {
    let mut normalized = raw.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("//?/") {
        if rest
            .as_bytes()
            .get(..4)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"UNC/"))
        {
            normalized = format!("//{}", &rest[4..]);
        } else {
            normalized = rest.to_string();
        }
    }
    let stripped = if normalized.len() >= 3
        && normalized.as_bytes()[0] == b'/'
        && normalized.as_bytes()[1].is_ascii_alphabetic()
        && normalized.as_bytes()[2] == b':'
    {
        &normalized[1..]
    } else {
        normalized.as_str()
    };
    let trimmed = stripped.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        format!("{trimmed}/")
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn normalize_workspace_identity(raw: &str) -> String {
    let normalized = normalize_workspace_path(raw);
    let is_windows_drive = normalized.len() >= 2
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':';
    if cfg!(windows) || is_windows_drive {
        normalized.to_ascii_lowercase()
    } else {
        normalized
    }
}

pub(crate) fn sanitize_display(value: Option<&str>) -> String {
    match value {
        None => "-".to_string(),
        Some(text) => text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect(),
    }
}

pub(crate) fn directory_matches(session_cwd: Option<&str>, target_dir: &Path) -> bool {
    let Some(cwd) = session_cwd.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if normalize_workspace_identity(cwd)
        == normalize_workspace_identity(&target_dir.to_string_lossy())
    {
        return true;
    }
    match (
        std::fs::canonicalize(cwd),
        std::fs::canonicalize(target_dir),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub(crate) fn same_session_id(left: &str, right: &str) -> bool {
    let l = left.trim();
    let r = right.trim();
    match (Uuid::parse_str(l), Uuid::parse_str(r)) {
        (Ok(a), Ok(b)) => a == b,
        _ => l == r,
    }
}

pub(crate) fn canonical_session_id(raw: &str) -> String {
    let trimmed = raw.trim();
    Uuid::parse_str(trimmed)
        .map(|u| u.to_string())
        .unwrap_or_else(|_| trimmed.to_string())
}

#[derive(Debug, Clone)]
pub(crate) struct LocalAgentConfig {
    pub program: String,
    pub https_proxy: String,
    pub timeout: Duration,
}

fn expand_tilde(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return PathBuf::from(home)
                .join(rest)
                .to_string_lossy()
                .into_owned();
        }
    }
    raw.to_string()
}

pub(crate) fn load_local_agent_config_from_path(
    prefs_path: &Path,
    runtime: &str,
    default_program: &str,
    timeout: Duration,
) -> LocalAgentConfig {
    let parsed = std::fs::read_to_string(prefs_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<StoredPreferences>(&raw).ok());
    let entry = parsed
        .and_then(|prefs| prefs.agents)
        .and_then(|agents| match runtime {
            "codex" => agents.codex,
            "antigravity" => agents.antigravity,
            "grok" => agents.grok,
            "claude" => agents.claude,
            _ => None,
        });
    let program = entry
        .as_ref()
        .and_then(|e| e.path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(expand_tilde)
        .unwrap_or_else(|| default_program.to_string());
    let https_proxy = entry
        .as_ref()
        .and_then(|e| e.https_proxy.as_deref())
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    LocalAgentConfig {
        program,
        https_proxy,
        timeout,
    }
}

pub(crate) fn load_local_agent_config(runtime: &str, default_program: &str) -> LocalAgentConfig {
    let Some(root) = default_user_data_root() else {
        return LocalAgentConfig {
            program: default_program.to_string(),
            https_proxy: String::new(),
            timeout: DEFAULT_LOCAL_TIMEOUT,
        };
    };
    load_local_agent_config_from_path(
        &root.join("preferences.json"),
        runtime,
        default_program,
        DEFAULT_LOCAL_TIMEOUT,
    )
}

pub(crate) fn proxy_env_overrides(https_proxy: &str) -> Vec<(String, String)> {
    let trimmed = https_proxy.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    vec![
        ("HTTPS_PROXY".to_string(), trimmed.to_string()),
        ("https_proxy".to_string(), trimmed.to_string()),
    ]
}

fn configure_tokio_command(cmd: &mut Command, extra_env: &[(String, String)]) {
    for key in collect_stripped_host_terminal_env_keys(std::env::vars_os()) {
        cmd.env_remove(key);
    }
    for (key, value) in extra_env {
        cmd.env(key, value);
    }
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Run a short-lived async operation from synchronous CLI commands safely even when called inside
/// `#[tokio::main]` (avoids nested runtime panics).
pub(crate) fn run_local_async<F, T>(fut: F) -> T
where
    F: std::future::Future<Output = T> + Send,
    T: Send,
{
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("local CLI tokio runtime");
                rt.block_on(fut)
            })
            .join()
            .expect("local CLI async worker panicked")
    })
}

#[derive(Debug)]
pub(crate) enum StdioRpcError {
    Io(String),
    Timeout,
    Rejected { code: i64, message: String },
}

impl std::fmt::Display for StdioRpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "stdio RPC I/O error: {msg}"),
            Self::Timeout => write!(f, "stdio RPC timed out"),
            Self::Rejected { code, message } => {
                write!(f, "stdio RPC rejected (code {code}): {message}")
            }
        }
    }
}

impl std::error::Error for StdioRpcError {}

/// Timeout-protected async stdio JSON-RPC 2.0 session for local CLI diagnostics.
/// Guarantees child process termination and reaping on close or drop (no orphan processes).
pub(crate) struct LocalRpcSession {
    child: Child,
    stdin: Option<ChildStdin>,
    reader: BufReader<ChildStdout>,
    next_id: i64,
    timeout: Duration,
}

fn is_exec_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.is_file()
            && std::fs::metadata(path)
                .map(|m| (m.permissions().mode() & 0o111) != 0)
                .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn resolve_in_path(program: &str) -> Option<PathBuf> {
    let trimmed = program.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path_obj = Path::new(trimmed);
    let is_explicit = trimmed.contains('/')
        || trimmed.contains('\\')
        || (trimmed.len() >= 2
            && trimmed.as_bytes()[1] == b':'
            && trimmed.as_bytes()[0].is_ascii_alphabetic());
    if is_explicit {
        return is_exec_file(path_obj).then(|| path_obj.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    #[cfg(windows)]
    let has_ext = path_obj.extension().is_some();
    for dir in std::env::split_paths(&path_var) {
        #[cfg(windows)]
        if !has_ext {
            for ext in ["exe", "cmd", "bat"] {
                let candidate = dir.join(format!("{trimmed}.{ext}"));
                if is_exec_file(&candidate) {
                    return Some(candidate);
                }
            }
        }
        let candidate = dir.join(trimmed);
        if is_exec_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Resolve a local CLI executable and unwrap Windows npm `codex.cmd` / `codex.ps1` shims
/// directly to `[node.exe, node_modules/@openai/codex/bin/codex.js, ...]` so `conflua codex`
/// works identically to the desktop runtime on Windows.
pub(crate) fn resolve_local_command(program: &str, args: &[&str]) -> (String, Vec<String>) {
    let resolved = resolve_in_path(program).unwrap_or_else(|| PathBuf::from(program));
    let ext = resolved
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if matches!(ext.as_deref(), Some("cmd" | "ps1"))
        && resolved
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("codex"))
    {
        if let Some(parent) = resolved.parent() {
            let entry = parent
                .join("node_modules")
                .join("@openai")
                .join("codex")
                .join("bin")
                .join("codex.js");
            if entry.is_file() {
                let sibling_node = parent.join("node.exe");
                let node = if sibling_node.is_file() {
                    Some(sibling_node)
                } else {
                    resolve_in_path("node.exe")
                        .or_else(|| resolve_in_path("node"))
                        .filter(|p| {
                            !matches!(
                                p.extension()
                                    .and_then(|e| e.to_str())
                                    .map(str::to_ascii_lowercase)
                                    .as_deref(),
                                Some("cmd" | "bat" | "ps1")
                            )
                        })
                };
                if let Some(node_exe) = node {
                    let mut full_args = Vec::with_capacity(args.len() + 1);
                    full_args.push(entry.to_string_lossy().into_owned());
                    full_args.extend(args.iter().map(|s| (*s).to_string()));
                    return (node_exe.to_string_lossy().into_owned(), full_args);
                }
            }
        }
    }
    (
        resolved.to_string_lossy().into_owned(),
        args.iter().map(|s| (*s).to_string()).collect(),
    )
}

impl LocalRpcSession {
    pub(crate) async fn spawn(
        program: &str,
        args: &[&str],
        extra_env: &[(String, String)],
        timeout: Duration,
    ) -> Result<Self, StdioRpcError> {
        let (resolved_program, resolved_args) = resolve_local_command(program, args);
        let mut cmd = Command::new(&resolved_program);
        cmd.args(&resolved_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        configure_tokio_command(&mut cmd, extra_env);

        let mut child = cmd
            .spawn()
            .map_err(|err| StdioRpcError::Io(format!("spawn {resolved_program} failed: {err}")))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| StdioRpcError::Io("missing stdin pipe".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| StdioRpcError::Io("missing stdout pipe".into()))?;

        Ok(Self {
            child,
            stdin: Some(stdin),
            reader: BufReader::new(stdout),
            next_id: 1,
            timeout,
        })
    }

    pub(crate) async fn notify(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<(), StdioRpcError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let mut encoded =
            serde_json::to_vec(&payload).map_err(|err| StdioRpcError::Io(err.to_string()))?;
        encoded.push(b'\n');

        let Some(stdin) = self.stdin.as_mut() else {
            return Err(StdioRpcError::Io("stdin closed".into()));
        };
        tokio::time::timeout(self.timeout, async {
            stdin.write_all(&encoded).await?;
            stdin.flush().await
        })
        .await
        .map_err(|_| StdioRpcError::Timeout)?
        .map_err(|err| StdioRpcError::Io(err.to_string()))
    }

    pub(crate) async fn call(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Value, StdioRpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let mut encoded =
            serde_json::to_vec(&payload).map_err(|err| StdioRpcError::Io(err.to_string()))?;
        encoded.push(b'\n');

        let Some(stdin) = self.stdin.as_mut() else {
            return Err(StdioRpcError::Io("stdin closed".into()));
        };
        let reader = &mut self.reader;
        tokio::time::timeout(self.timeout, async {
            stdin
                .write_all(&encoded)
                .await
                .map_err(|err| StdioRpcError::Io(err.to_string()))?;
            stdin
                .flush()
                .await
                .map_err(|err| StdioRpcError::Io(err.to_string()))?;

            let mut buf = String::new();
            loop {
                buf.clear();
                let n = reader
                    .read_line(&mut buf)
                    .await
                    .map_err(|err| StdioRpcError::Io(err.to_string()))?;
                if n == 0 {
                    return Err(StdioRpcError::Io("unexpected EOF from RPC peer".into()));
                }
                let Ok(val) = serde_json::from_str::<Value>(buf.trim()) else {
                    continue;
                };
                if val.get("id").and_then(Value::as_i64) != Some(id) {
                    continue;
                }
                if let Some(err_obj) = val.get("error").and_then(Value::as_object) {
                    let code = err_obj
                        .get("code")
                        .and_then(Value::as_i64)
                        .unwrap_or(-32000);
                    let message = err_obj
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("RPC error")
                        .to_string();
                    return Err(StdioRpcError::Rejected { code, message });
                }
                return Ok(val.get("result").cloned().unwrap_or(Value::Null));
            }
        })
        .await
        .map_err(|_| StdioRpcError::Timeout)?
    }

    pub(crate) async fn close(mut self) {
        self.stdin.take();
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.start_kill();
            let _ = tokio::time::timeout(CHILD_WAIT_TIMEOUT, self.child.wait()).await;
        }
    }
}

pub(crate) async fn run_cli_command_with_timeout(
    program: &str,
    args: &[&str],
    extra_env: &[(String, String)],
    timeout: Duration,
) -> Result<Output, StdioRpcError> {
    let (resolved_program, resolved_args) = resolve_local_command(program, args);
    let mut cmd = Command::new(&resolved_program);
    cmd.args(&resolved_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_tokio_command(&mut cmd, extra_env);

    let child = cmd
        .spawn()
        .map_err(|err| StdioRpcError::Io(format!("spawn {resolved_program} failed: {err}")))?;
    match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(err)) => Err(StdioRpcError::Io(err.to_string())),
        Err(_) => Err(StdioRpcError::Timeout),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_workspace_path_strips_windows_verbatim_prefixes() {
        assert_eq!(
            normalize_workspace_path(r"\\?\C:\Users\Demo\Repo\"),
            "C:/Users/Demo/Repo"
        );
        assert_eq!(
            normalize_workspace_path(r"\\?\UNC\server\share\repo\"),
            "//server/share/repo"
        );
        assert_eq!(normalize_workspace_path(r"\\?\D:\"), "D:/");
        assert_eq!(
            normalize_workspace_path(r"\\?\中文目录\repo"),
            "中文目录/repo"
        );
    }

    #[test]
    fn resolve_local_command_unwraps_npm_codex_cmd_and_ps1() {
        let dir = tempfile::tempdir().unwrap();
        let codex_cmd = dir.path().join("codex.cmd");
        let codex_ps1 = dir.path().join("codex.ps1");
        let node_exe = dir.path().join("node.exe");
        let entry = dir
            .path()
            .join("node_modules")
            .join("@openai")
            .join("codex")
            .join("bin")
            .join("codex.js");
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(&codex_cmd, "@echo off\r\n").unwrap();
        std::fs::write(&codex_ps1, "# ps1\n").unwrap();
        std::fs::write(&node_exe, "node").unwrap();
        std::fs::write(&entry, "// entry").unwrap();

        for shim in [&codex_cmd, &codex_ps1] {
            let (prog, argv) = resolve_local_command(
                &shim.to_string_lossy(),
                &["app-server", "--listen", "stdio://"],
            );
            assert_eq!(prog, node_exe.to_string_lossy());
            assert_eq!(
                argv,
                vec![
                    entry.to_string_lossy().into_owned(),
                    "app-server".to_string(),
                    "--listen".to_string(),
                    "stdio://".to_string(),
                ]
            );
        }
    }

    #[test]
    fn loads_agent_path_and_proxy_from_preferences_json() {
        let dir = tempfile::tempdir().unwrap();
        let prefs_file = dir.path().join("preferences.json");
        std::fs::write(
            &prefs_file,
            r#"{
                "agents": {
                    "codex": {
                        "path": "/custom/bin/codex",
                        "HTTPS_PROXY": "http://127.0.0.1:7890"
                    },
                    "antigravity": {
                        "path": "/custom/bin/agy",
                        "HTTPS_PROXY": "http://127.0.0.1:7891"
                    }
                }
            }"#,
        )
        .unwrap();

        let codex_cfg = load_local_agent_config_from_path(
            &prefs_file,
            "codex",
            "codex",
            Duration::from_secs(10),
        );
        assert_eq!(codex_cfg.program, "/custom/bin/codex");
        assert_eq!(codex_cfg.https_proxy, "http://127.0.0.1:7890");
        assert_eq!(
            proxy_env_overrides(&codex_cfg.https_proxy),
            vec![
                (
                    "HTTPS_PROXY".to_string(),
                    "http://127.0.0.1:7890".to_string()
                ),
                (
                    "https_proxy".to_string(),
                    "http://127.0.0.1:7890".to_string()
                ),
            ]
        );

        let agy_cfg = load_local_agent_config_from_path(
            &prefs_file,
            "antigravity",
            "agy",
            Duration::from_secs(10),
        );
        assert_eq!(agy_cfg.program, "/custom/bin/agy");
        assert_eq!(agy_cfg.https_proxy, "http://127.0.0.1:7891");

        // Missing file falls back cleanly to default program and empty proxy.
        let fallback = load_local_agent_config_from_path(
            &dir.path().join("missing.json"),
            "antigravity",
            "agy",
            Duration::from_secs(5),
        );
        assert_eq!(fallback.program, "agy");
        assert!(fallback.https_proxy.is_empty());
    }
}
