use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

use conflua_domain::models::AgentRuntime;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

use crate::agent_setup::{detect_platform, fallback_agent_executable, which_in_env};

use super::errors::ClaudeError;

pub type Frame = Value;
pub type EventHandler = Arc<dyn Fn(Frame) + Send + Sync>;
pub type CloseHandler = Arc<dyn Fn() + Send + Sync>;

/// Resolve native Claude executable, unwrapping Windows npm `.cmd`/`.ps1` shims when possible.
pub fn resolve_claude_command(command: &[String]) -> Result<Vec<String>, ClaudeError> {
    if command.is_empty() || command[0].trim().is_empty() {
        return Err(ClaudeError::Configuration(
            "Claude command cannot be blank".to_string(),
        ));
    }
    let env = crate::shell_env::cached_hydrated_env();
    let platform = detect_platform();
    let first = command[0].trim();
    let found = which_in_env(first, env, platform).or_else(|| {
        fallback_agent_executable(
            AgentRuntime::Claude,
            Some(first),
            Some(platform),
            None,
            Some(env),
        )
    });
    let mut path = PathBuf::from(found.unwrap_or_else(|| first.to_string()));
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if matches!(ext.as_deref(), Some("cmd" | "ps1")) {
        if let Some(parent) = path.parent() {
            let native = parent
                .join("node_modules")
                .join("@anthropic-ai")
                .join("claude-code")
                .join("bin")
                .join("claude.exe");
            if native.is_file() {
                path = native;
            }
        }
    }
    let final_ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if matches!(final_ext.as_deref(), Some("cmd" | "bat" | "ps1")) {
        return Err(ClaudeError::Configuration(
            "Expected a native Claude executable".to_string(),
        ));
    }
    let mut argv = Vec::with_capacity(command.len());
    argv.push(path.to_string_lossy().to_string());
    argv.extend(command[1..].iter().cloned());
    Ok(argv)
}

type PendingResponseMap = Arc<Mutex<HashMap<String, oneshot::Sender<Result<Frame, ClaudeError>>>>>;

/// Async JSON-Lines stream client for Claude Code `-p --input-format stream-json --output-format stream-json`.
pub struct ClaudeStreamClient {
    timeout: Duration,
    alive: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    pending: PendingResponseMap,
    write_tx: mpsc::UnboundedSender<Frame>,
    kill_tx: Mutex<Option<oneshot::Sender<()>>>,
}

impl ClaudeStreamClient {
    pub fn spawn(
        command: &[String],
        timeout: Duration,
        cwd: &Path,
        env_overrides: &BTreeMap<String, String>,
        on_event: EventHandler,
        on_close: CloseHandler,
    ) -> Result<Self, ClaudeError> {
        let argv = resolve_claude_command(command)?;
        let merged_env = crate::process::child_environment(Some(env_overrides));
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        crate::process::apply_clean_tokio_env(&mut cmd, &merged_env);
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }

        let mut child = cmd.spawn().map_err(|_| {
            ClaudeError::Configuration("Unable to start the Claude executable".into())
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| ClaudeError::Configuration("Missing Claude stdin pipe".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ClaudeError::Configuration("Missing Claude stdout pipe".into()))?;

        let alive = Arc::new(AtomicBool::new(true));
        let closed = Arc::new(AtomicBool::new(false));
        let pending: PendingResponseMap = Arc::new(Mutex::new(HashMap::new()));
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<Frame>();
        let (kill_tx, mut kill_rx) = oneshot::channel::<()>();

        let write_tx_for_read = write_tx.clone();
        let pending_for_read = Arc::clone(&pending);
        let alive_for_read = Arc::clone(&alive);
        let closed_for_read = Arc::clone(&closed);

        // Writer task
        let alive_for_write = Arc::clone(&alive);
        tokio::spawn(async move {
            let mut stdin = stdin;
            while let Some(frame) = write_rx.recv().await {
                if !alive_for_write.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut bytes) = serde_json::to_vec(&frame) else {
                    continue;
                };
                bytes.push(b'\n');
                if stdin.write_all(&bytes).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
            let _ = stdin.shutdown().await;
        });

        // Reader task: tolerates malformed JSON lines and unknown frame fields.
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(frame) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let Some(obj) = frame.as_object() else {
                    continue;
                };
                match obj.get("type").and_then(Value::as_str) {
                    Some("control_response") => {
                        handle_control_response(&pending_for_read, obj.get("response"));
                    }
                    Some("control_request") => {
                        let req_id = obj.get("request_id").cloned().unwrap_or(Value::Null);
                        let reply = json!({
                            "type": "control_response",
                            "response": {
                                "subtype": "error",
                                "request_id": req_id,
                                "error": "Unsupported client request",
                            }
                        });
                        if !closed_for_read.load(Ordering::SeqCst) {
                            let _ = write_tx_for_read.send(reply);
                        }
                    }
                    _ => {
                        on_event(frame);
                    }
                }
            }
            disconnect(&alive_for_read, &closed_for_read, &pending_for_read);
            on_close();
        });

        // Child lifecycle task
        let alive_for_wait = Arc::clone(&alive);
        let closed_for_wait = Arc::clone(&closed);
        let pending_for_wait = Arc::clone(&pending);
        tokio::spawn(async move {
            tokio::select! {
                _ = child.wait() => {}
                _ = &mut kill_rx => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
            }
            disconnect(&alive_for_wait, &closed_for_wait, &pending_for_wait);
        });

        Ok(Self {
            timeout,
            alive,
            closed,
            pending,
            write_tx,
            kill_tx: Mutex::new(Some(kill_tx)),
        })
    }

    pub fn is_alive(&self) -> bool {
        !self.closed.load(Ordering::SeqCst) && self.alive.load(Ordering::SeqCst)
    }

    pub fn send(&self, frame: Frame) -> Result<(), ClaudeError> {
        if !self.is_alive() {
            return Err(ClaudeError::Disconnected("Claude stream closed".into()));
        }
        self.write_tx
            .send(frame)
            .map_err(|_| ClaudeError::Disconnected("Claude stream closed".into()))
    }

    pub async fn call(&self, subtype: &str, mut params: Value) -> Result<Frame, ClaudeError> {
        let request_id = crate::agent_setup::types::new_uuid_v4().to_string();
        let (tx, rx) = oneshot::channel();
        {
            if !self.is_alive() {
                return Err(ClaudeError::Disconnected("Claude stream closed".into()));
            }
            let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            map.insert(request_id.clone(), tx);
        }

        let mut request_obj = match params.take() {
            Value::Object(m) => m,
            _ => serde_json::Map::new(),
        };
        request_obj.insert("subtype".to_string(), Value::String(subtype.to_string()));
        let frame = json!({
            "type": "control_request",
            "request_id": request_id,
            "request": Value::Object(request_obj),
        });
        if let Err(err) = self.send(frame) {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&request_id);
            }
            return Err(err);
        }

        match tokio::time::timeout(self.timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(ClaudeError::Disconnected("Claude stream closed".into())),
            Err(_) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&request_id);
                }
                Err(ClaudeError::Timeout(format!(
                    "Claude control request '{subtype}' timed out"
                )))
            }
        }
    }

    pub fn close(&self) {
        disconnect(&self.alive, &self.closed, &self.pending);
        if let Ok(mut guard) = self.kill_tx.lock() {
            if let Some(tx) = guard.take() {
                let _ = tx.send(());
            }
        }
    }
}

impl Drop for ClaudeStreamClient {
    fn drop(&mut self) {
        self.close();
    }
}

fn handle_control_response(pending: &PendingResponseMap, raw: Option<&Value>) {
    let Some(obj) = raw.and_then(Value::as_object) else {
        return;
    };
    let Some(request_id) = obj.get("request_id").and_then(Value::as_str) else {
        return;
    };
    let sender = pending
        .lock()
        .ok()
        .and_then(|mut map| map.remove(request_id));
    let Some(tx) = sender else {
        return;
    };
    match obj.get("subtype").and_then(Value::as_str) {
        Some("error") => {
            let msg = obj
                .get("error")
                .map(|v| {
                    v.as_str()
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| v.to_string())
                })
                .unwrap_or_else(|| "Request rejected".to_string());
            let _ = tx.send(Err(ClaudeError::Rejected(msg)));
        }
        Some("success") => {
            let resp = obj.get("response").cloned().unwrap_or_else(|| json!({}));
            if resp.is_object() {
                let _ = tx.send(Ok(resp));
            } else {
                let _ = tx.send(Err(ClaudeError::Disconnected(
                    "Invalid Claude response".into(),
                )));
            }
        }
        _ => {
            let _ = tx.send(Err(ClaudeError::Disconnected(
                "Invalid Claude response".into(),
            )));
        }
    }
}

fn disconnect(alive: &AtomicBool, closed: &AtomicBool, pending: &PendingResponseMap) {
    if closed.swap(true, Ordering::SeqCst) {
        return;
    }
    alive.store(false, Ordering::SeqCst);
    let drained: Vec<_> = pending
        .lock()
        .map(|mut map| map.drain().map(|(_, tx)| tx).collect())
        .unwrap_or_default();
    for tx in drained {
        let _ = tx.send(Err(ClaudeError::Disconnected(
            "Claude stream closed".into(),
        )));
    }
}
