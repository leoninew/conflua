use std::collections::{BTreeMap, HashMap};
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

pub type AcpNotificationHandler = Arc<dyn Fn(&str, &Value) + Send + Sync>;
pub type AcpCloseHandler = Arc<dyn Fn() + Send + Sync>;

struct Inner {
    runtime_label: String,
    next_id: AtomicU64,
    closed: AtomicBool,
    pending: Mutex<HashMap<u64, oneshot::Sender<RuntimeResult<Value>>>>,
    stdin: AsyncMutex<Option<ChildStdin>>,
}

/// Async stdio JSON-RPC 2.0 client shared by ACP runtimes (Antigravity / Grok Build).
pub struct AcpRpcClient {
    inner: Arc<Inner>,
    process: AsyncMutex<Option<ManagedProcess>>,
    reader_task: AsyncMutex<Option<JoinHandle<()>>>,
    default_timeout: Duration,
}

impl AcpRpcClient {
    pub async fn spawn(
        command: &[String],
        runtime_label: impl Into<String>,
        default_timeout: Duration,
        env_overrides: Option<&BTreeMap<String, String>>,
        on_notification: Option<AcpNotificationHandler>,
    ) -> RuntimeResult<Self> {
        Self::spawn_with_close(
            command,
            runtime_label,
            default_timeout,
            env_overrides,
            on_notification,
            None,
        )
        .await
    }

    pub async fn spawn_with_close(
        command: &[String],
        runtime_label: impl Into<String>,
        default_timeout: Duration,
        env_overrides: Option<&BTreeMap<String, String>>,
        on_notification: Option<AcpNotificationHandler>,
        on_close: Option<AcpCloseHandler>,
    ) -> RuntimeResult<Self> {
        let label = runtime_label.into();
        let Some((program, args)) = command.split_first() else {
            return Err(RuntimeError::Configuration {
                runtime: label,
                message: "ACP command cannot be blank".into(),
            });
        };
        if program.trim().is_empty() {
            return Err(RuntimeError::Configuration {
                runtime: label,
                message: "ACP executable cannot be blank".into(),
            });
        }
        let env = child_environment(env_overrides);
        let runtime_hint = match label.to_ascii_lowercase().as_str() {
            "antigravity" | "agy" => Some(conflua_domain::models::AgentRuntime::Antigravity),
            s if s.contains("grok") => Some(conflua_domain::models::AgentRuntime::Grok),
            _ => None,
        };
        let resolved_program = resolve_executable_in_env(program, runtime_hint, &env);
        let mut cmd = Command::new(&resolved_program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        apply_clean_tokio_env(&mut cmd, &env);
        configure_tokio_process_group(&mut cmd);

        let mut child = cmd.spawn().map_err(|err| RuntimeError::Process {
            runtime: label.clone(),
            message: format!("failed to spawn {label} ACP command {program:?}: {err}"),
        })?;
        let stdin = child.stdin.take().ok_or_else(|| RuntimeError::Process {
            runtime: label.clone(),
            message: "ACP child stdin unavailable".into(),
        })?;
        let stdout = child.stdout.take().ok_or_else(|| RuntimeError::Process {
            runtime: label.clone(),
            message: "ACP child stdout unavailable".into(),
        })?;

        let inner = Arc::new(Inner {
            runtime_label: label,
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            pending: Mutex::new(HashMap::new()),
            stdin: AsyncMutex::new(Some(stdin)),
        });

        let reader_inner = Arc::clone(&inner);
        let reader_task = tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                    tracing::debug!(
                        runtime = %reader_inner.runtime_label,
                        "ignoring non-JSON line from ACP stdout"
                    );
                    continue;
                };
                let Some(obj) = val.as_object() else {
                    continue;
                };
                if let Some(method) = obj.get("method").and_then(Value::as_str) {
                    let params = obj.get("params").cloned().unwrap_or(Value::Null);
                    if let Some(req_id) = obj.get("id") {
                        let reply = json!({
                            "jsonrpc": "2.0",
                            "id": req_id,
                            "error": { "code": -32601, "message": "Unsupported server request" }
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
                    } else if let Some(ref cb) = on_notification {
                        cb(method, &params);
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
                    .and_then(|mut m| m.remove(&resp_id));
                let Some(tx) = sender else {
                    continue;
                };
                if let Some(err) = obj.get("error") {
                    let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32000);
                    let message = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Invalid ACP error payload")
                        .to_string();
                    let _ = tx.send(Err(RuntimeError::RpcRejected {
                        runtime: reader_inner.runtime_label.clone(),
                        code,
                        message,
                        data: err.get("data").cloned(),
                    }));
                } else if let Some(result) = obj.get("result") {
                    let _ = tx.send(Ok(result.clone()));
                } else {
                    let _ = tx.send(Err(RuntimeError::Disconnected {
                        runtime: reader_inner.runtime_label.clone(),
                        message: "Invalid ACP result payload".into(),
                    }));
                }
            }

            reader_inner.closed.store(true, Ordering::SeqCst);
            if let Ok(mut map) = reader_inner.pending.lock() {
                for (_, tx) in map.drain() {
                    let _ = tx.send(Err(RuntimeError::Disconnected {
                        runtime: reader_inner.runtime_label.clone(),
                        message: "ACP transport closed".into(),
                    }));
                }
            }
            if let Some(ref cb) = on_close {
                cb();
            }
        });

        Ok(Self {
            inner,
            process: AsyncMutex::new(Some(ManagedProcess::new(child, Duration::from_millis(300)))),
            reader_task: AsyncMutex::new(Some(reader_task)),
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

    pub fn cancel_pending(&self, id: u64) {
        if let Ok(mut m) = self.inner.pending.lock() {
            m.remove(&id);
        }
    }

    /// Non-blocking JSON-RPC request dispatch: allocate `id`, register the pending waiter,
    /// write and flush the frame to stdin, then immediately return `(id, rx)` without waiting
    /// for the response.
    pub async fn send_request(
        &self,
        method: &str,
        params: Value,
    ) -> RuntimeResult<(u64, oneshot::Receiver<RuntimeResult<Value>>)> {
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let mut encoded = serde_json::to_vec(&payload).map_err(|e| RuntimeError::Disconnected {
            runtime: self.inner.runtime_label.clone(),
            message: format!("failed to encode ACP request: {e}"),
        })?;
        encoded.push(b'\n');

        let (tx, rx) = oneshot::channel();
        {
            let mut m = self.inner.pending.lock().unwrap_or_else(|e| e.into_inner());
            if self.inner.closed.load(Ordering::SeqCst) {
                return Err(RuntimeError::Disconnected {
                    runtime: self.inner.runtime_label.clone(),
                    message: "ACP transport is closed".into(),
                });
            }
            m.insert(id, tx);
        }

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
            self.cancel_pending(id);
            return Err(RuntimeError::Disconnected {
                runtime: self.inner.runtime_label.clone(),
                message: format!("failed to write to ACP stdin: {err}"),
            });
        }
        Ok((id, rx))
    }

    pub async fn call_with_timeout(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> RuntimeResult<Value> {
        let (id, rx) = self.send_request(method, params).await?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(RuntimeError::Disconnected {
                runtime: self.inner.runtime_label.clone(),
                message: format!("ACP transport closed while awaiting {method}"),
            }),
            Err(_) => {
                self.cancel_pending(id);
                Err(RuntimeError::Timeout {
                    runtime: self.inner.runtime_label.clone(),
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
            runtime: self.inner.runtime_label.clone(),
            message: format!("failed to encode ACP notification: {e}"),
        })?;
        encoded.push(b'\n');
        let mut guard = self.inner.stdin.lock().await;
        let Some(stdin) = guard.as_mut() else {
            return Err(RuntimeError::Disconnected {
                runtime: self.inner.runtime_label.clone(),
                message: "ACP stdin closed".into(),
            });
        };
        stdin
            .write_all(&encoded)
            .await
            .map_err(|e| RuntimeError::Disconnected {
                runtime: self.inner.runtime_label.clone(),
                message: format!("failed to write ACP notification: {e}"),
            })?;
        stdin.flush().await.map_err(|e| RuntimeError::Disconnected {
            runtime: self.inner.runtime_label.clone(),
            message: format!("failed to flush ACP notification: {e}"),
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
                    runtime: self.inner.runtime_label.clone(),
                    message: "ACP transport closed".into(),
                }));
            }
        }
    }
}
