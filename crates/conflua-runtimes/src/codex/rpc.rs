use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};
use tokio::sync::{oneshot, Mutex as AsyncMutex};
use tokio::task::JoinHandle;

use crate::process::{
    apply_clean_tokio_env, child_environment, configure_tokio_process_group,
    resolve_executable_in_env, ManagedProcess,
};
use crate::traits::{RuntimeError, RuntimeResult};

pub type CodexNotificationHandler = Arc<dyn Fn(&str, &Value) + Send + Sync>;
pub type CodexCloseHandler = Arc<dyn Fn() + Send + Sync>;

/// Unwrap official Windows npm Codex shims (`codex.cmd` / `codex.ps1`) to `[node, codex.js, ...]`.
///
/// Mirrors Python `conflua.infrastructure.codex.rpc.resolve_codex_command`:
/// - Direct native binaries (and custom non-`.ps1` wrappers such as test `.cmd` stubs) pass through.
/// - Official npm `codex.cmd` / `codex.ps1` with sibling `node_modules/@openai/codex/bin/codex.js`
///   are launched directly through `node` to avoid `cmd.exe` quoting quirks and support `.ps1`.
/// - Non-unwrappable `.ps1` shims fail fast with a clear configuration error.
pub fn resolve_codex_command(
    command: &[String],
    env: &BTreeMap<String, String>,
) -> RuntimeResult<Vec<String>> {
    let Some((program, args)) = command.split_first() else {
        return Err(RuntimeError::Configuration {
            runtime: "codex".into(),
            message: "Codex command cannot be empty".into(),
        });
    };
    let resolved_program = resolve_executable_in_env(
        program,
        Some(conflua_domain::models::AgentRuntime::Codex),
        env,
    );
    let path = PathBuf::from(&resolved_program);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if matches!(ext.as_deref(), Some("cmd" | "ps1")) {
        let is_codex_shim = path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("codex"));
        if is_codex_shim {
            if let Some(parent) = path.parent() {
                let entry = parent
                    .join("node_modules")
                    .join("@openai")
                    .join("codex")
                    .join("bin")
                    .join("codex.js");
                if entry.is_file() {
                    let sibling_node = parent.join("node.exe");
                    let node_path = if sibling_node.is_file() {
                        Some(sibling_node)
                    } else {
                        let platform = crate::agent_setup::detect_platform();
                        crate::agent_setup::which_in_env("node", env, platform)
                            .map(PathBuf::from)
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
                    let Some(node) = node_path else {
                        return Err(RuntimeError::Configuration {
                            runtime: "codex".into(),
                            message: "Node executable not found for the Codex npm entry point"
                                .into(),
                        });
                    };
                    let mut out = Vec::with_capacity(args.len() + 2);
                    out.push(node.to_string_lossy().into_owned());
                    out.push(entry.to_string_lossy().into_owned());
                    out.extend(args.iter().cloned());
                    return Ok(out);
                }
            }
        }
        if ext.as_deref() == Some("ps1") {
            return Err(RuntimeError::Configuration {
                runtime: "codex".into(),
                message:
                    "Expected a native Codex executable, Node entry or official npm Codex shim"
                        .into(),
            });
        }
    }
    let mut out = Vec::with_capacity(args.len() + 1);
    out.push(resolved_program);
    out.extend(args.iter().cloned());
    Ok(out)
}

struct Inner {
    next_id: AtomicU64,
    closed: AtomicBool,
    close_notified: AtomicBool,
    pending: Mutex<HashMap<u64, oneshot::Sender<RuntimeResult<Value>>>>,
    stdin: AsyncMutex<Option<ChildStdin>>,
}

/// Async stdio JSON-RPC 2.0 client for `codex app-server --listen stdio://`.
/// Tolerates malformed stdout lines, unknown fields, and cleans up the child
/// process group on `close()` or `Drop`.
pub struct CodexStdioClient {
    inner: Arc<Inner>,
    process: AsyncMutex<Option<ManagedProcess>>,
    reader_task: AsyncMutex<Option<JoinHandle<()>>>,
    on_close: Option<CodexCloseHandler>,
    default_timeout: Duration,
}

impl CodexStdioClient {
    pub async fn spawn(
        command: &[String],
        default_timeout: Duration,
        env_overrides: Option<&BTreeMap<String, String>>,
        on_notification: Option<CodexNotificationHandler>,
    ) -> RuntimeResult<Self> {
        Self::spawn_with_close(
            command,
            default_timeout,
            env_overrides,
            on_notification,
            None,
        )
        .await
    }

    pub async fn spawn_with_close(
        command: &[String],
        default_timeout: Duration,
        env_overrides: Option<&BTreeMap<String, String>>,
        on_notification: Option<CodexNotificationHandler>,
        on_close: Option<CodexCloseHandler>,
    ) -> RuntimeResult<Self> {
        let env = child_environment(env_overrides);
        let resolved_argv = resolve_codex_command(command, &env)?;
        let Some((resolved_program, resolved_args)) = resolved_argv.split_first() else {
            return Err(RuntimeError::Configuration {
                runtime: "codex".into(),
                message: "Codex command cannot be empty".into(),
            });
        };
        let mut cmd = Command::new(resolved_program);
        cmd.args(resolved_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        apply_clean_tokio_env(&mut cmd, &env);
        configure_tokio_process_group(&mut cmd);

        let mut child = cmd.spawn().map_err(|err| RuntimeError::Process {
            runtime: "codex".into(),
            message: format!("failed to spawn Codex executable {resolved_program:?}: {err}"),
        })?;
        let stdin = child.stdin.take().ok_or_else(|| RuntimeError::Process {
            runtime: "codex".into(),
            message: "Codex child stdin unavailable".into(),
        })?;
        let stdout = child.stdout.take().ok_or_else(|| RuntimeError::Process {
            runtime: "codex".into(),
            message: "Codex child stdout unavailable".into(),
        })?;

        let inner = Arc::new(Inner {
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            close_notified: AtomicBool::new(false),
            pending: Mutex::new(HashMap::new()),
            stdin: AsyncMutex::new(Some(stdin)),
        });

        let reader_inner = Arc::clone(&inner);
        let reader_on_close = on_close.clone();
        let reader_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
                    tracing::debug!("ignoring malformed non-JSON line from Codex stdout");
                    continue;
                };
                let Some(obj) = value.as_object() else {
                    continue;
                };

                if let Some(method) = obj.get("method").and_then(Value::as_str) {
                    let params = obj.get("params").cloned().unwrap_or(Value::Null);
                    if let Some(req_id) = obj.get("id") {
                        // Reject unsupported server-initiated requests cleanly.
                        let reply = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": {
                                "code": -32601,
                                "message": "This client has no request handler."
                            }
                        });
                        if let Ok(mut guard) = reader_inner.stdin.try_lock() {
                            if let Some(stdin) = guard.as_mut() {
                                if let Ok(mut encoded) = serde_json::to_vec(&reply) {
                                    encoded.push(b'\n');
                                    let _ = stdin.write_all(&encoded).await;
                                    let _ = stdin.flush().await;
                                }
                            }
                        }
                    } else if let Some(ref handler) = on_notification {
                        handler(method, &params);
                    }
                    continue;
                }

                let Some(resp_id) = obj.get("id").and_then(Value::as_u64) else {
                    continue;
                };
                let sender = reader_inner
                    .pending
                    .lock()
                    .ok()
                    .and_then(|mut map| map.remove(&resp_id));
                let Some(tx) = sender else {
                    continue;
                };
                if let Some(err_val) = obj.get("error") {
                    let parsed_err = err_val.as_object().and_then(|err_obj| {
                        let code = err_obj.get("code").and_then(Value::as_i64)?;
                        let message = err_obj.get("message").and_then(Value::as_str)?;
                        Some((code, message.to_string(), err_obj.get("data").cloned()))
                    });
                    if let Some((code, message, data)) = parsed_err {
                        let _ = tx.send(Err(RuntimeError::RpcRejected {
                            runtime: "codex".into(),
                            code,
                            message,
                            data,
                        }));
                    } else {
                        let _ = tx.send(Err(RuntimeError::Disconnected {
                            runtime: "codex".into(),
                            message: "Invalid Codex RPC error".into(),
                        }));
                    }
                } else if let Some(result) = obj.get("result") {
                    let _ = tx.send(Ok(result.clone()));
                } else {
                    let _ = tx.send(Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex RPC response (missing result/error)".into(),
                    }));
                }
            }

            reader_inner.closed.store(true, Ordering::SeqCst);
            if let Ok(mut map) = reader_inner.pending.lock() {
                for (_, tx) in map.drain() {
                    let _ = tx.send(Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Codex stdio transport closed".into(),
                    }));
                }
            }
            if let Some(ref handler) = reader_on_close {
                if !reader_inner.close_notified.swap(true, Ordering::SeqCst) {
                    handler();
                }
            }
        });

        Ok(Self {
            inner,
            process: AsyncMutex::new(Some(ManagedProcess::new(child, Duration::from_millis(300)))),
            reader_task: AsyncMutex::new(Some(reader_task)),
            on_close,
            default_timeout,
        })
    }

    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::SeqCst)
    }

    pub async fn call(&self, method: &str, params: Value) -> RuntimeResult<Value> {
        self.call_with_timeout(method, params, self.default_timeout)
            .await
    }

    pub async fn call_with_timeout(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> RuntimeResult<Value> {
        if self.inner.closed.load(Ordering::SeqCst) {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Codex transport is closed".into(),
            });
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        if let Ok(mut map) = self.inner.pending.lock() {
            map.insert(id, tx);
        }
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let mut encoded = serde_json::to_vec(&payload).map_err(|e| RuntimeError::Disconnected {
            runtime: "codex".into(),
            message: format!("failed to encode JSON-RPC request: {e}"),
        })?;
        encoded.push(b'\n');

        let write_res = {
            let mut guard = self.inner.stdin.lock().await;
            match guard.as_mut() {
                Some(stdin) => {
                    let r = stdin.write_all(&encoded).await;
                    if r.is_ok() {
                        stdin.flush().await
                    } else {
                        r
                    }
                }
                None => Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "stdin closed",
                )),
            }
        };
        if let Err(err) = write_res {
            if let Ok(mut map) = self.inner.pending.lock() {
                map.remove(&id);
            }
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: format!("failed to write to Codex stdin: {err}"),
            });
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: format!("Codex RPC closed while awaiting {method}"),
            }),
            Err(_) => {
                if let Ok(mut map) = self.inner.pending.lock() {
                    map.remove(&id);
                }
                Err(RuntimeError::Timeout {
                    runtime: "codex".into(),
                    operation: method.to_string(),
                })
            }
        }
    }

    pub async fn notify(&self, method: &str, params: Value) -> RuntimeResult<()> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let mut encoded = serde_json::to_vec(&payload).map_err(|e| RuntimeError::Disconnected {
            runtime: "codex".into(),
            message: format!("failed to encode notification: {e}"),
        })?;
        encoded.push(b'\n');
        let mut guard = self.inner.stdin.lock().await;
        let Some(stdin) = guard.as_mut() else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Codex stdin closed".into(),
            });
        };
        stdin
            .write_all(&encoded)
            .await
            .map_err(|e| RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: format!("failed to write notification: {e}"),
            })?;
        stdin.flush().await.map_err(|e| RuntimeError::Disconnected {
            runtime: "codex".into(),
            message: format!("failed to flush notification: {e}"),
        })
    }

    pub async fn close(&self) {
        self.inner.closed.store(true, Ordering::SeqCst);
        {
            let mut stdin = self.inner.stdin.lock().await;
            stdin.take();
        }
        if let Some(mut proc) = self.process.lock().await.take() {
            proc.shutdown().await;
        }
        if let Some(handle) = self.reader_task.lock().await.take() {
            handle.abort();
        }
        if let Ok(mut map) = self.inner.pending.lock() {
            for (_, tx) in map.drain() {
                let _ = tx.send(Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Codex transport closed".into(),
                }));
            }
        }
        if let Some(ref handler) = self.on_close {
            if !self.inner.close_notified.swap(true, Ordering::SeqCst) {
                handler();
            }
        }
    }
}

/// Persist a single Codex configuration key via the stdio `codex app-server` JSON-RPC interface.
pub async fn write_codex_config(
    executable: &str,
    key: &str,
    value: Value,
    env_overrides: Option<&BTreeMap<String, String>>,
    timeout: Duration,
) -> RuntimeResult<()> {
    let deadline = tokio::time::Instant::now() + timeout;
    let remaining = || -> RuntimeResult<Duration> {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() {
            Err(RuntimeError::Timeout {
                runtime: "codex".into(),
                operation: format!("config/batchWrite({key})"),
            })
        } else {
            Ok(rem)
        }
    };

    let command = vec![
        executable.to_string(),
        "app-server".to_string(),
        "--listen".to_string(),
        "stdio://".to_string(),
    ];
    let client = CodexStdioClient::spawn(&command, remaining()?, env_overrides, None).await?;
    let outcome = async {
        client
            .call_with_timeout(
                "initialize",
                json!({
                    "clientInfo": {
                        "name": "conflua",
                        "version": conflua_domain::VERSION,
                    }
                }),
                remaining()?,
            )
            .await?;
        client.notify("initialized", json!({})).await?;
        let result = client
            .call_with_timeout(
                "config/batchWrite",
                json!({
                    "edits": [{
                        "keyPath": key,
                        "value": value,
                        "mergeStrategy": "replace",
                    }]
                }),
                remaining()?,
            )
            .await?;
        let status = result.get("status").and_then(Value::as_str);
        if status != Some("ok") {
            return Err(RuntimeError::Process {
                runtime: "codex".into(),
                message: format!("Codex settings write was overridden for {key}"),
            });
        }
        Ok(())
    }
    .await;
    client.close().await;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_codex_command_unwraps_npm_cmd_and_ps1_shims() {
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

        let env = BTreeMap::new();
        for shim in [&codex_cmd, &codex_ps1] {
            let argv = resolve_codex_command(
                &[
                    shim.to_string_lossy().into_owned(),
                    "app-server".into(),
                    "--listen".into(),
                    "stdio://".into(),
                ],
                &env,
            )
            .expect("unwrap npm shim");
            assert_eq!(
                argv,
                vec![
                    node_exe.to_string_lossy().into_owned(),
                    entry.to_string_lossy().into_owned(),
                    "app-server".to_string(),
                    "--listen".to_string(),
                    "stdio://".to_string(),
                ]
            );
        }

        // Un-unwrappable .ps1 fails with clear configuration error instead of OS error 193.
        let orphan_ps1 = dir.path().join("custom.ps1");
        std::fs::write(&orphan_ps1, "# orphan").unwrap();
        let err =
            resolve_codex_command(&[orphan_ps1.to_string_lossy().into_owned()], &env).unwrap_err();
        assert!(matches!(err, RuntimeError::Configuration { .. }));
    }
}
