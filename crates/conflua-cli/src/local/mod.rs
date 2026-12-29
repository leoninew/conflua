pub mod agy;
pub mod codex;
pub mod worktree;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

use crate::client::ConfluaClientError;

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
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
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
    if cfg!(windows) {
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
    let Some(cwd) = session_cwd else {
        return false;
    };
    normalize_workspace_identity(cwd) == normalize_workspace_identity(&target_dir.to_string_lossy())
}

#[derive(Debug)]
#[allow(dead_code)]
pub(crate) enum StdioRpcError {
    Io(String),
    Rejected { code: i64, message: String },
}

/// Minimal stdio JSON-RPC 2.0 single-shot session helper for local CLI diagnostics.
pub(crate) fn stdio_rpc_session(
    program: &str,
    args: &[&str],
    requests: &[(&str, Value)],
) -> Result<Vec<Value>, StdioRpcError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    conflua_domain::host_env::strip_host_terminal_env_from_command(&mut cmd, std::env::vars_os());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|err| StdioRpcError::Io(format!("spawn {program} failed: {err}")))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| StdioRpcError::Io("missing stdin pipe".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| StdioRpcError::Io("missing stdout pipe".into()))?;
    let mut reader = BufReader::new(stdout);

    let result = (|| -> Result<Vec<Value>, StdioRpcError> {
        let mut results = Vec::with_capacity(requests.len());
        for (idx, (method, params)) in requests.iter().enumerate() {
            let id = (idx + 1) as i64;
            let req = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params,
            });
            let line =
                serde_json::to_string(&req).map_err(|err| StdioRpcError::Io(err.to_string()))?;
            stdin
                .write_all(line.as_bytes())
                .and_then(|_| stdin.write_all(b"\n"))
                .and_then(|_| stdin.flush())
                .map_err(|err| StdioRpcError::Io(err.to_string()))?;

            let mut buf = String::new();
            loop {
                buf.clear();
                let n = reader
                    .read_line(&mut buf)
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
                results.push(val.get("result").cloned().unwrap_or(Value::Null));
                break;
            }
        }
        Ok(results)
    })();

    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    result
}
