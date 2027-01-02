use crate::terminal::{TerminalActivityEvent, TerminalHub, TerminalTurnStatus};
use crate::traits::{
    AgentRuntimeAdapter, DeliveryRequest, RuntimeError, RuntimeKind, SessionStatus,
    SubmissionMethod,
};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::acp::antigravity::AntigravityDialect;
use crate::acp::grok::GrokDialect;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::tempdir;

fn make_req(sid: &str, seq: i64, content: &str) -> DeliveryRequest {
    DeliveryRequest {
        delivery_id: format!("d-{sid}-{seq}"),
        channel_id: "c1".into(),
        sender_channel_id: None,
        message_seq: seq,
        sender: "u".into(),
        recipient: "a".into(),
        target_session_id: sid.into(),
        client_message_id: format!("cm-{sid}-{seq}"),
        workspace_path: "/tmp".into(),
        content: content.into(),
        refer_message_seq: None,
        capabilities: vec![],
        images: vec![],
        steer_if_active: false,
        preferred_reasoning_effort: None,
        prompt_mode: crate::traits::PromptMode::Collaboration,
        direct_context_header: None,
    }
}

fn write_stub_acp(dir: &std::path::Path) -> String {
    let script = dir.join("stub_acp.py");
    let body = r#"import json, os, sys, threading, time
sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")
thought_key = "reasoning_effort" if "--always-approve" in sys.argv else "thought_level"
write_lock = threading.Lock()
pending_prompts = {}
pending_lock = threading.Lock()

def send(obj):
    line = json.dumps(obj) + "\n"
    with write_lock:
        sys.stdout.write(line)
        sys.stdout.flush()

def handle_delayed_prompt(req_id, delay):
    time.sleep(delay)
    send({"jsonrpc": "2.0", "id": req_id, "result": {"turnId": f"t-{req_id}", "pid": os.getpid()}})

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        with write_lock:
            sys.stdout.write("NOISY LOG LINE\n")
            sys.stdout.flush()
        send({"jsonrpc":"2.0","id":req_id,"result":{"protocolVersion":1,"unknown":True,"pid":os.getpid()}})
    elif method == "session/list":
        send({"jsonrpc":"2.0","id":req_id,"result":{"sessions":[{"sessionId":"s-1","title":"Demo","cwd":"/tmp","extra":1}]}})
    elif method == "session/resume":
        send({"jsonrpc":"2.0","id":req_id,"result":{"pid":os.getpid(),"configOptions":[{"id":"model","currentValue":"m-a","options":[{"value":"m-a","name":"Model A"},{"value":"m-b","name":"Model B"}]},{"id":thought_key,"currentValue":"medium","options":[{"value":"low"},{"value":"medium"},{"value":"high"}]}]}})
    elif method == "session/set_config_option":
        cid = params.get("configId")
        val = params.get("value")
        send({"jsonrpc":"2.0","id":req_id,"result":{"configOptions":[{"id":"model","currentValue":val if cid=="model" else "m-a","options":[{"value":"m-a"},{"value":"m-b"}]},{"id":thought_key,"currentValue":val if cid==thought_key else "medium","options":[{"value":"low"},{"value":"medium"},{"value":"high"}]}]}})
    elif method == "session/prompt":
        prompt_text = ((params.get("prompt") or [{}])[0]).get("text", "")
        if "HANG_UNTIL_CANCEL" in prompt_text:
            sid = params.get("sessionId")
            with pending_lock:
                pending_prompts.setdefault(sid, []).append(req_id)
        elif "SLOW_PROMPT" in prompt_text:
            threading.Thread(target=handle_delayed_prompt, args=(req_id, 1.2), daemon=True).start()
        else:
            send({"jsonrpc":"2.0","id":req_id,"result":{"turnId":"t-42","pid":os.getpid()}})
    elif method == "session/cancel":
        sid = params.get("sessionId")
        with pending_lock:
            waiting = pending_prompts.pop(sid, [])
        for wid in waiting:
            send({"jsonrpc":"2.0","id":wid,"result":{"stopReason":"cancelled"}})
    else:
        send({"jsonrpc":"2.0","id":req_id,"result":{}})
"#;
    fs::write(&script, body).unwrap();
    script.display().to_string()
}

#[tokio::test]
async fn antigravity_and_grok_dialects_work_over_stub_acp() {
    let dir = tempdir().unwrap();
    let script = write_stub_acp(dir.path());

    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script.clone()],
            "http://127.0.0.1:9081",
        ),
    );
    let sessions = agy.list_sessions(Some("/tmp")).await.unwrap();
    assert_eq!(sessions[0].id, "s-1");

    let receipt = agy.deliver(&make_req("s-1", 1, "hello")).await.unwrap();
    assert_eq!(receipt.method, SubmissionMethod::Prompt);
    assert!(
        receipt.submission_id.starts_with("acp-"),
        "expected acp-<req_id>, got {}",
        receipt.submission_id
    );

    let models = agy.list_models(Some("s-1")).await.unwrap();
    assert_eq!(models.len(), 2);

    let updated = agy
        .update_session_model("s-1", Some("m-b"), Some("high"))
        .await
        .unwrap();
    assert_eq!(updated.model.as_deref(), Some("m-b"));
    assert_eq!(updated.reasoning_effort.as_deref(), Some("high"));

    let bad_effort = agy
        .update_session_model("s-1", None, Some("bogus"))
        .await
        .unwrap_err();
    assert!(matches!(
        bad_effort,
        RuntimeError::RpcRejected { code: -32602, .. }
    ));
    agy.interrupt("s-1").await.unwrap();
    agy.shutdown().await;

    let grok = AcpRuntimeAdapter::new(
        GrokDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script, "agent".into()],
            "http://127.0.0.1:9081",
        ),
    );
    let g_state = grok.open_session("s-1", "/tmp").await.unwrap();
    assert_eq!(g_state.current_model_id.as_deref(), Some("m-a"));
    assert_eq!(g_state.current_reasoning_effort.as_deref(), Some("medium"));
    let g_upd = grok
        .update_session_model("s-1", Some("m-b"), Some("high"))
        .await
        .unwrap();
    assert_eq!(g_upd.reasoning_effort.as_deref(), Some("high"));
    grok.shutdown().await;
}

#[tokio::test]
async fn slow_prompt_returns_immediately_and_finishes_in_background_beyond_timeout() {
    let dir = tempdir().unwrap();
    let script = write_stub_acp(dir.path());
    let hub = TerminalHub::default();
    let activity_hits = Arc::new(AtomicUsize::new(0));
    let hits_cb = Arc::clone(&activity_hits);

    let mut cfg = AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081");
    cfg.timeout = Duration::from_millis(600);
    let agy = AcpRuntimeAdapter::new(AntigravityDialect, cfg)
        .with_terminal_hub(hub.clone())
        .with_activity_callback(Arc::new(move |_| {
            hits_cb.fetch_add(1, Ordering::SeqCst);
        }));

    // Warm session so we measure pure deliver() latency.
    agy.open_session("s-slow", "/tmp").await.unwrap();
    let start = Instant::now();
    let receipt = agy
        .deliver(&make_req("s-slow", 1, "SLOW_PROMPT"))
        .await
        .unwrap();
    let elapsed = start.elapsed();

    assert!(receipt.submission_id.starts_with("acp-"));
    assert!(
        elapsed < Duration::from_millis(200),
        "deliver must return immediately without waiting for prompt, took {elapsed:?}"
    );
    assert_eq!(agy.session_presence("s-slow").0, SessionStatus::Active);

    // Wait for the 1.2s slow prompt to complete in the background (2x config.timeout).
    let mut finished = false;
    for _ in 0..40 {
        if agy.session_presence("s-slow").0 == SessionStatus::Idle {
            finished = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(finished, "slow prompt should complete and return to Idle");
    assert!(activity_hits.load(Ordering::SeqCst) >= 2);

    let sub = hub.subscribe_events("s-slow").unwrap();
    assert!(sub.initial_events.iter().any(|ev| matches!(
        ev,
        TerminalActivityEvent::TurnFinished {
            turn_id,
            status: TerminalTurnStatus::Completed,
            duration_ms: Some(ms),
            ..
        } if turn_id == &receipt.submission_id && *ms >= 900
    )));
    agy.shutdown().await;
}

#[tokio::test]
async fn hanging_prompt_cancel_emits_turn_finished_cancelled_and_restores_idle() {
    let dir = tempdir().unwrap();
    let script = write_stub_acp(dir.path());
    let hub = TerminalHub::default();

    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
    )
    .with_terminal_hub(hub.clone());

    let receipt = agy
        .deliver(&make_req("s-cancel", 1, "HANG_UNTIL_CANCEL"))
        .await
        .unwrap();
    assert_eq!(agy.session_presence("s-cancel").0, SessionStatus::Active);

    let intr = agy.interrupt("s-cancel").await.unwrap();
    assert!(intr.interrupted);
    assert_eq!(intr.detail.as_deref(), Some(receipt.submission_id.as_str()));

    let mut became_idle = false;
    for _ in 0..30 {
        if agy.session_presence("s-cancel").0 == SessionStatus::Idle {
            became_idle = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(became_idle, "cancelled prompt must restore Idle state");

    let idle_intr = agy.interrupt("s-cancel").await.unwrap();
    assert!(!idle_intr.interrupted);
    assert!(idle_intr.detail.is_none());

    let sub = hub.subscribe_events("s-cancel").unwrap();
    assert!(sub.initial_events.iter().any(|ev| matches!(
        ev,
        TerminalActivityEvent::TurnFinished {
            turn_id,
            status: TerminalTurnStatus::Cancelled,
            ..
        } if turn_id == &receipt.submission_id
    )));
    agy.shutdown().await;
}

#[tokio::test]
async fn concurrent_sessions_are_isolated_closing_one_keeps_other_alive() {
    let dir = tempdir().unwrap();
    let script = write_stub_acp(dir.path());
    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
    );

    agy.open_session("s-a", "/tmp").await.unwrap();
    agy.open_session("s-b", "/tmp").await.unwrap();
    assert_eq!(agy.session_presence("s-a").0, SessionStatus::Idle);
    assert_eq!(agy.session_presence("s-b").0, SessionStatus::Idle);

    agy.close_session("s-a").await.unwrap();
    assert_eq!(agy.session_presence("s-a").0, SessionStatus::Offline);
    assert_eq!(agy.session_presence("s-b").0, SessionStatus::Idle);

    let receipt = agy
        .deliver(&make_req("s-b", 2, "still alive"))
        .await
        .unwrap();
    assert!(receipt.submission_id.starts_with("acp-"));
    agy.shutdown().await;
}

#[tokio::test]
async fn grok_defers_second_delivery_while_prompt_is_active() {
    let dir = tempdir().unwrap();
    let script = write_stub_acp(dir.path());
    let grok = AcpRuntimeAdapter::new(
        GrokDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script, "agent".into()],
            "http://127.0.0.1:9081",
        ),
    );

    let first = grok
        .deliver(&make_req("s-grok", 1, "HANG_UNTIL_CANCEL"))
        .await
        .unwrap();
    assert!(first.submission_id.starts_with("acp-"));
    assert_eq!(grok.session_presence("s-grok").0, SessionStatus::Active);

    let second_err = grok
        .deliver(&make_req("s-grok", 2, "queued follow-up"))
        .await
        .unwrap_err();
    assert!(
        matches!(second_err, RuntimeError::DeliveryDeferred { ref runtime, .. } if runtime == "grok"),
        "expected DeliveryDeferred for grok while busy, got {second_err:?}"
    );

    grok.interrupt("s-grok").await.unwrap();
    let mut became_idle = false;
    for _ in 0..30 {
        if grok.session_presence("s-grok").0 == SessionStatus::Idle {
            became_idle = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(became_idle);
    grok.shutdown().await;
}

#[test]
fn grok_cli_models_and_auth_error_detection() {
    let out = "Header\nAvailable models:\n  - grok-4 (default)\n  * grok-3-mini\n";
    let models = GrokDialect::parse_cli_models_output(out).unwrap();
    assert_eq!(models, vec!["grok-4", "grok-3-mini"]);
    assert!(GrokDialect::is_auth_failure_output(
        "401 Unauthorized: invalid API key"
    ));
    assert!(!GrokDialect::is_auth_failure_output("network timeout"));
}

fn write_strict_stateful_stub_acp(dir: &std::path::Path) -> (String, std::path::PathBuf) {
    let state_path = dir.join("strict_sessions.json");
    let calls_path = dir.join("strict_calls.jsonl");
    let lock_path = dir.join("strict_sessions.lock");
    fs::write(&state_path, r#"{"sessions":{}}"#).unwrap();

    let script = dir.join("strict_stub_acp.py");
    let body = format!(
        r#"import json, os, sys, threading, time, uuid
from contextlib import contextmanager
from pathlib import Path

sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")

STATE_FILE = Path({state:?})
CALLS_FILE = Path({calls:?})
LOCK_FILE = Path({lock:?})

if os.name == "nt":
    import msvcrt

    @contextmanager
    def file_lock():
        with LOCK_FILE.open("a+b") as lf:
            while True:
                try:
                    lf.seek(0)
                    msvcrt.locking(lf.fileno(), msvcrt.LK_NBLCK, 1)
                    break
                except OSError:
                    time.sleep(0.005)
            try:
                yield
            finally:
                lf.seek(0)
                msvcrt.locking(lf.fileno(), msvcrt.LK_UNLCK, 1)
else:
    import fcntl

    @contextmanager
    def file_lock():
        with LOCK_FILE.open("a+", encoding="utf-8") as lf:
            fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
            try:
                yield
            finally:
                fcntl.flock(lf.fileno(), fcntl.LOCK_UN)

is_grok = "agent" in sys.argv
thought_key = "reasoning_effort" if is_grok else "thought_level"
default_model = "grok-3-mini" if is_grok else "gemini-4-carbon"
model_options = (
    [{{"value": "grok-3-mini", "name": "Grok 3 Mini"}}, {{"value": "grok-4", "name": "Grok 4"}}]
    if is_grok
    else [
        {{"value": "gemini-4-carbon", "name": "Gemini 4 Carbon"}},
        {{"value": "gemini-4-neon", "name": "Gemini 4 Neon"}},
    ]
)

write_lock = threading.Lock()
pending_prompts = {{}}
pending_lock = threading.Lock()

def send(obj):
    line = json.dumps(obj) + "\n"
    with write_lock:
        sys.stdout.write(line)
        sys.stdout.flush()

def record_call(method, params):
    with file_lock():
        with CALLS_FILE.open("a", encoding="utf-8") as fh:
            fh.write(json.dumps({{
                "pid": os.getpid(),
                "argv": sys.argv[1:],
                "method": method,
                "params": params,
            }}) + "\n")

def update_state(fn):
    with file_lock():
        doc = json.loads(STATE_FILE.read_text(encoding="utf-8"))
        res = fn(doc)
        STATE_FILE.write_text(json.dumps(doc), encoding="utf-8")
        return res

def make_config_options(rec):
    return [
        {{"id": "model", "currentValue": rec["model"], "options": model_options}},
        {{
            "id": thought_key,
            "currentValue": rec["effort"],
            "options": [{{"value": "low"}}, {{"value": "medium"}}, {{"value": "high"}}, {{"value": "xhigh"}}],
        }},
    ]

def handle_delayed_prompt(req_id, delay):
    time.sleep(delay)
    send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    record_call(method, params)

    if method == "initialize":
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"protocolVersion": 1}}}})
    elif method == "session/new":
        if "--omit-session-id" in sys.argv:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
            continue
        def _create(doc):
            sid = str(uuid.uuid4())
            doc["sessions"][sid] = {{
                "cwd": params.get("cwd", ""),
                "model": default_model,
                "effort": "high",
                "mode": None,
                "closed": False,
            }}
            return sid
        sid = update_state(_create)
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": sid}}}})
    elif method == "session/resume":
        sid = str(params.get("sessionId") or "")
        def _resume(doc):
            rec = doc["sessions"].get(sid)
            if rec is None:
                return None
            rec["closed"] = False
            return dict(rec)
        rec = update_state(_resume)
        if rec is None:
            send({{
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {{
                    "code": -32000,
                    "message": f"Failed to read session {{sid}}; retry, or load it with session/load",
                }},
            }})
        else:
            send({{
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {{"configOptions": make_config_options(rec)}},
            }})
    elif method == "session/set_config_option":
        sid = str(params.get("sessionId") or "")
        cid = params.get("configId")
        val = params.get("value")
        def _set_opt(doc):
            rec = doc["sessions"].get(sid)
            if rec is None:
                return None
            if cid == "model":
                rec["model"] = val
            elif cid == thought_key:
                rec["effort"] = val
            elif cid == "mode":
                rec["mode"] = val
            return dict(rec)
        rec = update_state(_set_opt)
        if rec is None:
            send({{"jsonrpc": "2.0", "id": req_id, "error": {{"code": -32000, "message": "Unknown session"}}}})
        else:
            send({{
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {{"configOptions": make_config_options(rec)}},
            }})
    elif method == "session/close":
        sid = str(params.get("sessionId") or "")
        def _close(doc):
            rec = doc["sessions"].get(sid)
            if rec is None:
                return False
            rec["closed"] = True
            return True
        ok = update_state(_close)
        if ok:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
        else:
            send({{"jsonrpc": "2.0", "id": req_id, "error": {{"code": -32000, "message": "Unknown session"}}}})
    elif method == "session/prompt":
        prompt_text = ((params.get("prompt") or [{{}}])[0]).get("text", "")
        sid = str(params.get("sessionId") or "")
        if "HANG_UNTIL_CANCEL" in prompt_text:
            with pending_lock:
                pending_prompts.setdefault(sid, []).append(req_id)
        elif "SLOW_PROMPT" in prompt_text:
            threading.Thread(target=handle_delayed_prompt, args=(req_id, 0.4), daemon=True).start()
        else:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
    elif method == "session/cancel":
        sid = str(params.get("sessionId") or "")
        with pending_lock:
            waiting = pending_prompts.pop(sid, [])
        for wid in waiting:
            send({{"jsonrpc": "2.0", "id": wid, "result": {{"stopReason": "cancelled"}}}})
    else:
        if req_id is not None:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
"#,
        state = state_path.to_string_lossy(),
        calls = calls_path.to_string_lossy(),
        lock = lock_path.to_string_lossy(),
    );
    fs::write(&script, body).unwrap();
    (script.display().to_string(), calls_path)
}

fn read_logged_calls(path: &std::path::Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect()
}

#[tokio::test]
async fn create_session_antigravity_uses_session_new_applies_mode_model_effort_and_delivers_nonblocking(
) {
    let dir = tempdir().unwrap();
    let (script, calls_path) = write_strict_stateful_stub_acp(dir.path());
    let mut cfg = AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081");
    cfg.permission = "sandbox-auto".into();
    let agy = AcpRuntimeAdapter::new(AntigravityDialect, cfg);

    // Sanity check: calling open_session/session/resume with a fabricated UUID fails just like real `agy`.
    let fake_sid = crate::agent_setup::types::new_uuid_v4().to_string();
    let resume_err = agy
        .open_session(&fake_sid, "/tmp/ws-agy")
        .await
        .unwrap_err();
    assert!(
        matches!(
            resume_err,
            RuntimeError::RpcRejected { ref message, .. }
                if message.contains("Failed to read session")
        ),
        "expected RpcRejected for unknown session ID, got {resume_err:?}"
    );

    let info = agy
        .create_session("/tmp/ws-agy", Some("gemini-4-neon"), Some("low"))
        .await
        .unwrap();
    assert!(
        uuid::Uuid::parse_str(&info.id).is_ok(),
        "expected real UUID from session/new, got {}",
        info.id
    );
    assert_eq!(info.runtime, RuntimeKind::Antigravity);
    assert_eq!(info.provider, "antigravity");
    assert_eq!(info.status, SessionStatus::Idle);
    assert_eq!(info.model.as_deref(), Some("gemini-4-neon"));
    assert_eq!(info.reasoning_effort.as_deref(), Some("low"));
    assert_eq!(info.cwd.as_deref(), Some("/tmp/ws-agy"));
    assert_eq!(agy.session_presence(&info.id).0, SessionStatus::Idle);

    // Immediately deliver a slow prompt without spawning/resuming a new session.
    let mut req = make_req(&info.id, 1, "SLOW_PROMPT");
    req.workspace_path = "/tmp/ws-agy".into();
    let start = Instant::now();
    let receipt = agy.deliver(&req).await.unwrap();
    assert!(receipt.submission_id.starts_with("acp-"));
    assert!(start.elapsed() < Duration::from_millis(250));
    assert_eq!(agy.session_presence(&info.id).0, SessionStatus::Active);

    let mut finished = false;
    for _ in 0..30 {
        if agy.session_presence(&info.id).0 == SessionStatus::Idle {
            finished = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(finished, "slow prompt should complete and return to Idle");

    agy.close_session(&info.id).await.unwrap();
    assert_eq!(agy.session_presence(&info.id).0, SessionStatus::Offline);

    let calls = read_logged_calls(&calls_path);
    // Filter out the initial negative open_session attempt on fake_sid.
    let new_call = calls
        .iter()
        .find(|c| c.get("method").and_then(Value::as_str) == Some("session/new"))
        .expect("session/new must be called");
    let alloc_pid = new_call.get("pid").and_then(Value::as_i64).unwrap();
    let alloc_argv: Vec<&str> = new_call["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(!alloc_argv.contains(&"--sandbox"));
    assert_eq!(new_call["params"]["cwd"].as_str(), Some("/tmp/ws-agy"));
    assert_eq!(new_call["params"]["mcpServers"], json!([]));

    // Allocator process must close its temporary session handle before worker resumes it.
    assert!(calls.iter().any(|c| {
        c.get("pid").and_then(Value::as_i64) == Some(alloc_pid)
            && c.get("method").and_then(Value::as_str) == Some("session/close")
            && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
    }));

    // Exactly one session/resume for the real session ID on the worker process (not re-resumed on deliver).
    let resume_calls: Vec<&Value> = calls
        .iter()
        .filter(|c| {
            c.get("method").and_then(Value::as_str) == Some("session/resume")
                && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
        })
        .collect();
    assert_eq!(resume_calls.len(), 1);
    let worker_resume = resume_calls[0];
    let worker_pid = worker_resume.get("pid").and_then(Value::as_i64).unwrap();
    assert_ne!(worker_pid, alloc_pid);
    let worker_argv: Vec<&str> = worker_resume["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(worker_argv.contains(&"--sandbox"));
    assert_eq!(
        worker_resume["params"]["_meta"]["antigravity"]["systemPrompt"]["append"]
            .as_str()
            .map(|s| !s.is_empty()),
        Some(true)
    );
    let mcp_env = worker_resume["params"]["mcpServers"][0]["env"]
        .as_array()
        .unwrap();
    assert!(mcp_env
        .iter()
        .any(|e| e["name"] == "CONFLUA_SESSION_ID" && e["value"] == info.id));
    assert!(mcp_env
        .iter()
        .any(|e| e["name"] == "CONFLUA_URL" && e["value"] == "http://127.0.0.1:9081"));

    let worker_config_calls: Vec<(&str, &str)> = calls
        .iter()
        .filter(|c| {
            c.get("pid").and_then(Value::as_i64) == Some(worker_pid)
                && c.get("method").and_then(Value::as_str) == Some("session/set_config_option")
        })
        .map(|c| {
            (
                c["params"]["configId"].as_str().unwrap_or(""),
                c["params"]["value"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        worker_config_calls,
        vec![
            ("mode", "auto"),
            ("model", "gemini-4-neon"),
            ("thought_level", "low"),
        ]
    );

    // Worker also called session/close when close_session ran.
    assert!(calls.iter().any(|c| {
        c.get("pid").and_then(Value::as_i64) == Some(worker_pid)
            && c.get("method").and_then(Value::as_str) == Some("session/close")
            && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
    }));
}

#[tokio::test]
async fn create_session_grok_uses_session_new_applies_model_effort_and_keeps_worker_ready() {
    let dir = tempdir().unwrap();
    let (script, calls_path) = write_strict_stateful_stub_acp(dir.path());
    let grok = AcpRuntimeAdapter::new(
        GrokDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script, "agent".into()],
            "http://127.0.0.1:9081",
        ),
    );

    let fake_sid = crate::agent_setup::types::new_uuid_v4().to_string();
    assert!(matches!(
        grok.open_session(&fake_sid, "/tmp/ws-grok").await,
        Err(RuntimeError::RpcRejected { .. })
    ));

    let info = grok
        .create_session("/tmp/ws-grok", Some("grok-4"), Some("low"))
        .await
        .unwrap();
    assert!(uuid::Uuid::parse_str(&info.id).is_ok());
    assert_eq!(info.runtime, RuntimeKind::Grok);
    assert_eq!(info.provider, "grok");
    assert_eq!(info.status, SessionStatus::Idle);
    assert_eq!(info.model.as_deref(), Some("grok-4"));
    assert_eq!(info.reasoning_effort.as_deref(), Some("low"));
    assert_eq!(info.cwd.as_deref(), Some("/tmp/ws-grok"));

    // New Grok worker handles non-blocking prompt immediately and still defers concurrent prompts.
    let mut req1 = make_req(&info.id, 1, "HANG_UNTIL_CANCEL");
    req1.workspace_path = "/tmp/ws-grok".into();
    let receipt = grok.deliver(&req1).await.unwrap();
    assert!(receipt.submission_id.starts_with("acp-"));
    assert_eq!(grok.session_presence(&info.id).0, SessionStatus::Active);

    let mut req2 = make_req(&info.id, 2, "second");
    req2.workspace_path = "/tmp/ws-grok".into();
    assert!(matches!(
        grok.deliver(&req2).await,
        Err(RuntimeError::DeliveryDeferred { ref runtime, .. }) if runtime == "grok"
    ));

    grok.interrupt(&info.id).await.unwrap();
    for _ in 0..30 {
        if grok.session_presence(&info.id).0 == SessionStatus::Idle {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(grok.session_presence(&info.id).0, SessionStatus::Idle);
    grok.shutdown().await;

    let calls = read_logged_calls(&calls_path);
    let new_call = calls
        .iter()
        .find(|c| c.get("method").and_then(Value::as_str) == Some("session/new"))
        .expect("Grok create_session must call session/new");
    let alloc_argv: Vec<&str> = new_call["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(!alloc_argv.contains(&"--always-approve"));

    let worker_resume = calls
        .iter()
        .find(|c| {
            c.get("method").and_then(Value::as_str) == Some("session/resume")
                && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
        })
        .expect("Grok worker must resume allocated session");
    let worker_pid = worker_resume.get("pid").and_then(Value::as_i64).unwrap();
    let worker_argv: Vec<&str> = worker_resume["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(worker_argv.contains(&"--always-approve"));
    assert!(worker_resume["params"]["_meta"]["rules"]
        .as_str()
        .is_some_and(|s| !s.is_empty()));

    let worker_config_calls: Vec<(&str, &str)> = calls
        .iter()
        .filter(|c| {
            c.get("pid").and_then(Value::as_i64) == Some(worker_pid)
                && c.get("method").and_then(Value::as_str) == Some("session/set_config_option")
        })
        .map(|c| {
            (
                c["params"]["configId"].as_str().unwrap_or(""),
                c["params"]["value"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        worker_config_calls,
        vec![("model", "grok-4"), ("reasoning_effort", "low")]
    );
    // Shutdown closes remote Grok session cleanly.
    assert!(calls.iter().any(|c| {
        c.get("pid").and_then(Value::as_i64) == Some(worker_pid)
            && c.get("method").and_then(Value::as_str) == Some("session/close")
            && c["params"]["sessionId"].as_str() == Some(info.id.as_str())
    }));
}

#[tokio::test]
async fn create_session_rejects_invalid_effort_without_leaking_worker_and_rejects_missing_id() {
    let dir = tempdir().unwrap();
    let (script, _calls_path) = write_strict_stateful_stub_acp(dir.path());
    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script.clone()],
            "http://127.0.0.1:9081",
        ),
    );
    let err = agy
        .create_session("/tmp", Some("gemini-4-neon"), Some("bogus-effort"))
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        RuntimeError::RpcRejected { code: -32602, .. }
    ));
    assert!(agy.workers.lock().unwrap().is_empty());

    let broken_agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script, "--omit-session-id".into()],
            "http://127.0.0.1:9081",
        ),
    );
    let missing_err = broken_agy
        .create_session("/tmp", Some("gemini-4-neon"), None)
        .await
        .unwrap_err();
    assert!(matches!(
        missing_err,
        RuntimeError::Disconnected { ref message, .. }
            if message.contains("did not return a sessionId")
    ));
}

fn write_streaming_events_stub_acp(dir: &std::path::Path) -> String {
    let script = dir.join("streaming_events_stub_acp.py");
    let body = r#"import json, os, sys, threading, time

sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")

write_lock = threading.Lock()
pending_lock = threading.Lock()
pending_prompts = {}

def send(obj):
    line = json.dumps(obj) + "\n"
    with write_lock:
        sys.stdout.write(line)
        sys.stdout.flush()

def notify_update(sid, update):
    params = {"update": update}
    if sid is not None:
        params["sessionId"] = sid
    send({"jsonrpc": "2.0", "method": "session/update", "params": params})

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}

    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": 1}})
    elif method == "session/resume":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "configOptions": [
                    {"id": "model", "currentValue": "gemini-4-neon", "options": [{"value": "gemini-4-neon"}]}
                ]
            },
        })
    elif method == "session/prompt":
        sid = str(params.get("sessionId") or "")
        text = ((params.get("prompt") or [{}])[0]).get("text", "")
        if "FULL_TURN" in text:
            # Foreign sessionId update must be filtered out before reaching normalizer.
            notify_update("wrong-session", {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "FOREIGN_LEAK"},
            })
            notify_update(sid, {
                "sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "planning patch"},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-edit",
                "kind": "edit",
                "title": "Edit src/main.rs",
                "rawInput": {"path": "src/main.rs"},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-edit",
                "status": "in_progress",
                "rawOutput": "writing file",
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-edit",
                "status": "completed",
                "content": [{
                    "type": "diff",
                    "path": "src/main.rs",
                    "oldText": "let x = 1;\n",
                    "newText": "let x = 2;\n",
                }],
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-mcp",
                "title": "MCP Tool message_publish",
                "rawInput": {"content": "all done", "mentioned_member_ids": ["u1"]},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc-mcp",
                "status": "completed",
                "rawOutput": json.dumps({
                    "requestId": "req_live_1",
                    "data": {"seq": 9, "recipientIds": ["u1"]},
                }),
            })
            notify_update(sid, {
                "sessionUpdate": "plan",
                "entries": [{"content": "Ship fix", "status": "completed"}],
            })
            notify_update(sid, {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "Done!"},
            })
            notify_update(None, {
                "sessionUpdate": "available_commands_update",
                "availableCommands": [{"name": "lint", "description": "Run lint"}],
            })
            notify_update(None, {
                "sessionUpdate": "session_info_update",
                "title": "Refactored   Session",
            })
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        elif "CANCEL_MID_TOOL" in text:
            notify_update(sid, {
                "sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "starting long command"},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-long",
                "kind": "execute",
                "title": "cargo test",
            })
            with pending_lock:
                pending_prompts.setdefault(sid, []).append(req_id)
        elif "CRASH_MID_TURN" in text:
            notify_update(sid, {
                "sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "about to crash"},
            })
            notify_update(sid, {
                "sessionUpdate": "tool_call",
                "toolCallId": "tc-crash",
                "kind": "execute",
                "title": "boom",
            })
            time.sleep(0.05)
            os._exit(1)
        elif "RENAME_ONLY" in text:
            notify_update(None, {
                "sessionUpdate": "session_info_update",
                "title": "Survived Panic",
            })
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        else:
            notify_update(sid, {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "quick reply"},
            })
            send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
    elif method == "session/cancel":
        sid = str(params.get("sessionId") or "")
        with pending_lock:
            waiting = pending_prompts.pop(sid, [])
        for wid in waiting:
            send({"jsonrpc": "2.0", "id": wid, "result": {"stopReason": "cancelled"}})
    else:
        if req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "result": {}})
"#;
    fs::write(&script, body).unwrap();
    script.display().to_string()
}

fn event_turn_id(ev: &TerminalActivityEvent) -> Option<&str> {
    match ev {
        TerminalActivityEvent::TurnStarted { turn_id, .. }
        | TerminalActivityEvent::TurnFinished { turn_id, .. }
        | TerminalActivityEvent::ReasoningDelta { turn_id, .. }
        | TerminalActivityEvent::ReasoningCompleted { turn_id, .. }
        | TerminalActivityEvent::StepStarted { turn_id, .. }
        | TerminalActivityEvent::StepOutputDelta { turn_id, .. }
        | TerminalActivityEvent::StepFinished { turn_id, .. }
        | TerminalActivityEvent::PlanUpdated { turn_id, .. }
        | TerminalActivityEvent::AssistantDelta { turn_id, .. }
        | TerminalActivityEvent::AssistantCompleted { turn_id, .. } => Some(turn_id.as_str()),
        TerminalActivityEvent::Error { turn_id, .. } => turn_id.as_deref(),
    }
}

#[tokio::test]
async fn managed_acp_session_with_normalizer_runs_full_turn_without_implicit_turns_or_duplicates() {
    use crate::acp::terminal::AcpEventNormalizer;
    use crate::terminal::{
        ConfluaMcpFieldValue, TerminalFileAction, TerminalPlanStatus, TerminalStepKind,
        TerminalStepStatus,
    };

    let dir = tempdir().unwrap();
    let script = write_streaming_events_stub_acp(dir.path());
    let hub = TerminalHub::default();
    let normalizer = Arc::new(AcpEventNormalizer::new(hub.clone()));

    // Intentionally attach BOTH `with_terminal_hub` and `with_terminal_event_handler`
    // to prove legacy direct hub TurnStarted/TurnFinished writes are suppressed once
    // the unified handler is configured.
    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
    )
    .with_terminal_hub(hub.clone())
    .with_terminal_event_handler(normalizer.as_handler());

    agy.deliver(&make_req("s-e2e", 1, "FULL_TURN"))
        .await
        .unwrap();

    let mut finished = false;
    for _ in 0..40 {
        let sub = hub.subscribe_events("s-e2e").unwrap();
        if sub
            .initial_events
            .iter()
            .any(|e| matches!(e, TerminalActivityEvent::TurnFinished { .. }))
        {
            finished = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(finished, "full turn should complete with TurnFinished");

    let events = hub
        .subscribe_events("s-e2e")
        .unwrap()
        .initial_events
        .clone();
    let types: Vec<&str> = events
        .iter()
        .map(TerminalActivityEvent::event_type)
        .collect();
    assert_eq!(
        types,
        vec![
            "turn_started",
            "reasoning_delta",
            "reasoning_completed",
            "step_started",
            "step_output_delta",
            "step_finished",
            "step_started",
            "step_finished",
            "plan_updated",
            "assistant_delta",
            "assistant_completed",
            "turn_finished",
        ]
    );
    // Every event shares the exact same turn_id (no implicit turn, no duplicate TurnStarted/Finished).
    let tid = event_turn_id(&events[0]).unwrap().to_string();
    assert_eq!(tid, "acp-turn-1");
    for ev in &events {
        assert_eq!(event_turn_id(ev), Some(tid.as_str()));
    }

    // Verify edit diff, confluaSummary, plan, durationMs, and filtered foreign sessionId.
    assert!(events.iter().any(|e| matches!(
        e,
        TerminalActivityEvent::StepFinished {
            item_id,
            kind: TerminalStepKind::FileChange,
            status: TerminalStepStatus::Completed,
            files: Some(files),
            ..
        } if item_id == "tc-edit"
            && files.len() == 1
            && files[0].path == "src/main.rs"
            && files[0].action == TerminalFileAction::Update
            && files[0].diff.as_deref().is_some_and(|d| d.contains("-let x = 1;") && d.contains("+let x = 2;"))
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        TerminalActivityEvent::StepFinished {
            item_id,
            kind: TerminalStepKind::Mcp,
            conflua_summary: Some(summary),
            ..
        } if item_id == "tc-mcp"
            && summary.action_key == "message_publish"
            && summary.fields.get("seq") == Some(&ConfluaMcpFieldValue::Int(9))
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        TerminalActivityEvent::PlanUpdated { entries, .. }
            if entries.len() == 1
                && entries[0].text == "Ship fix"
                && entries[0].status == TerminalPlanStatus::Completed
    )));
    assert!(matches!(
        events.last(),
        Some(TerminalActivityEvent::TurnFinished {
            status: TerminalTurnStatus::Completed,
            duration_ms: Some(_),
            error: None,
            ..
        })
    ));
    let ansi_text =
        String::from_utf8_lossy(&hub.subscribe("s-e2e").unwrap().initial_bytes).to_string();
    assert!(!ansi_text.contains("FOREIGN_LEAK"));

    // Verify session_info_update & available_commands_update were processed on the worker.
    let worker = agy.get_live_worker("s-e2e").expect("worker alive");
    assert_eq!(worker.snapshot().name, "Refactored Session");
    assert_eq!(
        worker.available_commands.lock().unwrap().as_slice(),
        &[AcpCommandOption {
            name: "lint".into(),
            description: "Run lint".into(),
        }]
    );

    agy.shutdown().await;
}

#[tokio::test]
async fn managed_acp_session_closes_streams_on_cancel_process_crash_and_send_failure() {
    use crate::acp::terminal::AcpEventNormalizer;
    use crate::terminal::TerminalStepStatus;

    let dir = tempdir().unwrap();
    let script = write_streaming_events_stub_acp(dir.path());
    let hub = TerminalHub::default();
    let normalizer = Arc::new(AcpEventNormalizer::new(hub.clone()));

    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
    )
    .with_terminal_event_handler(normalizer.as_handler());

    // 1. Cancel mid-tool -> ReasoningCompleted + StepFinished(Failed) + TurnFinished(Cancelled).
    agy.deliver(&make_req("s-cancel-norm", 1, "CANCEL_MID_TOOL"))
        .await
        .unwrap();
    // Wait until tool_call notification arrives so we know the turn is actively mid-tool.
    for _ in 0..30 {
        let sub = hub.subscribe_events("s-cancel-norm").unwrap();
        if sub
            .initial_events
            .iter()
            .any(|e| matches!(e, TerminalActivityEvent::StepStarted { .. }))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    agy.interrupt("s-cancel-norm").await.unwrap();
    for _ in 0..40 {
        let sub = hub.subscribe_events("s-cancel-norm").unwrap();
        if sub
            .initial_events
            .iter()
            .any(|e| matches!(e, TerminalActivityEvent::TurnFinished { .. }))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let cancel_evs = hub
        .subscribe_events("s-cancel-norm")
        .unwrap()
        .initial_events
        .clone();
    let cancel_tid = event_turn_id(&cancel_evs[0]).unwrap().to_string();
    for ev in &cancel_evs {
        assert_eq!(event_turn_id(ev), Some(cancel_tid.as_str()));
    }
    assert!(cancel_evs.iter().any(|e| matches!(
        e,
        TerminalActivityEvent::StepFinished {
            item_id,
            status: TerminalStepStatus::Failed,
            ..
        } if item_id == "tc-long"
    )));
    assert!(matches!(
        cancel_evs.last(),
        Some(TerminalActivityEvent::TurnFinished {
            status: TerminalTurnStatus::Cancelled,
            duration_ms: Some(_),
            ..
        })
    ));

    // 2. Child process crashes/EOFs mid-turn -> background task closes turn as Failed.
    agy.deliver(&make_req("s-crash", 1, "CRASH_MID_TURN"))
        .await
        .unwrap();
    for _ in 0..40 {
        let sub = hub.subscribe_events("s-crash").unwrap();
        if sub
            .initial_events
            .iter()
            .any(|e| matches!(e, TerminalActivityEvent::TurnFinished { .. }))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let crash_evs = hub
        .subscribe_events("s-crash")
        .unwrap()
        .initial_events
        .clone();
    let crash_tid = event_turn_id(&crash_evs[0]).unwrap().to_string();
    for ev in &crash_evs {
        assert_eq!(event_turn_id(ev), Some(crash_tid.as_str()));
    }
    assert!(matches!(
        crash_evs.last(),
        Some(TerminalActivityEvent::TurnFinished {
            status: TerminalTurnStatus::Failed,
            error: Some(_),
            duration_ms: Some(_),
            ..
        })
    ));

    // 3. send_request failure immediately backfills prompt_finished(failed) under same turn_id.
    agy.open_session("s-sendfail", "/tmp").await.unwrap();
    let dead_worker = agy.get_live_worker("s-sendfail").unwrap();
    dead_worker.rpc.close().await;
    let send_err = dead_worker.submit_prompt("will fail".into(), &[]).await;
    assert!(matches!(send_err, Err(RuntimeError::Disconnected { .. })));
    let fail_evs = hub
        .subscribe_events("s-sendfail")
        .unwrap()
        .initial_events
        .clone();
    assert_eq!(fail_evs.len(), 2);
    let fail_tid = event_turn_id(&fail_evs[0]).unwrap().to_string();
    assert_eq!(event_turn_id(&fail_evs[1]), Some(fail_tid.as_str()));
    assert!(matches!(
        &fail_evs[0],
        TerminalActivityEvent::TurnStarted { prompt: Some(p), .. } if p == "will fail"
    ));
    assert!(matches!(
        &fail_evs[1],
        TerminalActivityEvent::TurnFinished {
            status: TerminalTurnStatus::Failed,
            error: Some(_),
            duration_ms: Some(_),
            ..
        }
    ));

    agy.shutdown().await;
}

#[tokio::test]
async fn dynamic_terminal_event_handler_attaches_to_existing_worker_and_isolates_panics() {
    use crate::acp::terminal::AcpEventNormalizer;

    let dir = tempdir().unwrap();
    let script = write_streaming_events_stub_acp(dir.path());
    let hub = TerminalHub::default();
    let normalizer = Arc::new(AcpEventNormalizer::new(hub.clone()));

    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(vec!["python3".into(), script], "http://127.0.0.1:9081"),
    );
    // Open worker BEFORE attaching handler.
    agy.open_session("s-dyn", "/tmp").await.unwrap();
    agy.set_terminal_event_handler(Some(normalizer.as_handler()));

    agy.deliver(&make_req("s-dyn", 1, "hello")).await.unwrap();
    for _ in 0..30 {
        let sub = hub.subscribe_events("s-dyn").unwrap();
        if sub
            .initial_events
            .iter()
            .any(|e| matches!(e, TerminalActivityEvent::TurnFinished { .. }))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let types: Vec<&str> = hub
        .subscribe_events("s-dyn")
        .unwrap()
        .initial_events
        .iter()
        .map(TerminalActivityEvent::event_type)
        .collect();
    assert_eq!(
        types,
        vec![
            "turn_started",
            "assistant_delta",
            "assistant_completed",
            "turn_finished",
        ]
    );

    // Replace with a panicking handler; worker must isolate panic and still apply session_info_update.
    agy.set_terminal_event_handler(Some(Arc::new(|_, _| {
        panic!("simulated terminal handler panic");
    })));
    agy.deliver(&make_req("s-dyn", 2, "RENAME_ONLY"))
        .await
        .unwrap();
    let worker = agy.get_live_worker("s-dyn").unwrap();
    let mut renamed = false;
    for _ in 0..30 {
        if worker.snapshot().name == "Survived Panic" {
            renamed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        renamed,
        "worker must survive panicking terminal handler and still apply session_info_update"
    );
    agy.shutdown().await;
}

#[tokio::test]
async fn list_sessions_uses_ttl_cache_and_singleflight_and_live_snapshot_avoids_spawn() {
    let dir = tempdir().unwrap();
    let counter_path = dir.path().join("list_count.txt");
    let script = dir.path().join("counting_acp.py");
    let body = format!(
        r#"import json, sys, time
from pathlib import Path
sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")
COUNTER = Path({counter:?})
def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    m = msg.get("method")
    rid = msg.get("id")
    if m == "initialize":
        send({{"jsonrpc":"2.0","id":rid,"result":{{"protocolVersion":1}}}})
    elif m == "session/list":
        time.sleep(0.06)
        with COUNTER.open("a", encoding="utf-8") as f:
            f.write("1\n")
        send({{"jsonrpc":"2.0","id":rid,"result":{{"sessions":[{{"sessionId":"s-live","title":"Live Demo","cwd":"/tmp"}}]}}}})
    elif m == "session/resume":
        send({{"jsonrpc":"2.0","id":rid,"result":{{"configOptions":[{{"id":"model","currentValue":"m-a","options":[{{"value":"m-a"}}]}}]}}}})
    else:
        send({{"jsonrpc":"2.0","id":rid,"result":{{}}}})
"#,
        counter = counter_path.to_string_lossy()
    );
    fs::write(&script, body).unwrap();

    let agy = Arc::new(AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script.display().to_string()],
            "http://127.0.0.1:9081",
        ),
    ));

    // 4 concurrent calls on cold cache coalesce into 1 subprocess via singleflight.
    let (r1, r2, r3, r4) = tokio::join!(
        agy.list_sessions(Some("/tmp")),
        agy.list_sessions(Some("/tmp")),
        agy.list_sessions(Some("/tmp")),
        agy.list_sessions(Some("/tmp")),
    );
    assert_eq!(r1.unwrap()[0].id, "s-live");
    assert_eq!(r2.unwrap()[0].id, "s-live");
    assert_eq!(r3.unwrap()[0].id, "s-live");
    assert_eq!(r4.unwrap()[0].id, "s-live");

    // Subsequent call within 4s TTL also hits cache without spawning.
    let cached = agy.list_sessions(Some("/tmp")).await.unwrap();
    assert_eq!(cached.len(), 1);
    let spawns = fs::read_to_string(&counter_path)
        .unwrap_or_default()
        .lines()
        .count();
    assert_eq!(spawns, 1, "expected exactly 1 ACP session/list spawn");

    // Open live worker and confirm live_session_snapshot returns immediately without spawning.
    agy.open_session("s-live", "/tmp").await.unwrap();
    let snap = agy
        .live_session_snapshot("S-LIVE")
        .expect("must find live worker case-insensitively");
    assert_eq!(snap.status, SessionStatus::Idle);
    let spawns_after = fs::read_to_string(&counter_path)
        .unwrap_or_default()
        .lines()
        .count();
    assert_eq!(spawns_after, 1);

    agy.shutdown().await;
}

#[tokio::test]
async fn acp_create_and_resume_apply_dynamic_effort_and_degrade_on_unsupported() {
    let dir = tempdir().unwrap();
    let script = dir.path().join("dynamic_effort_grok.py");
    let body = r#"import json, sys
sys.stdin.reconfigure(encoding="utf-8", errors="strict")
sys.stdout.reconfigure(encoding="utf-8", errors="strict")

current_model = "grok-4"
current_effort = "low"
efforts = ["low", "medium", "high"]

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def config_opts():
    return [
        {"id": "model", "currentValue": current_model, "options": [{"value": "grok-4"}]},
        {"id": "reasoning_effort", "currentValue": current_effort, "options": [{"value": e} for e in efforts]},
    ]

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    m = msg.get("method")
    rid = msg.get("id")
    params = msg.get("params") or {}
    if m == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": 1}})
    elif m == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "11111111-1111-4111-8111-111111111111"}})
    elif m == "session/close":
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif m == "session/list":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessions": [{"sessionId": "11111111-1111-4111-8111-111111111111", "title": "Grok Worker", "cwd": "/tmp"}]}})
    elif m == "session/resume":
        send({"jsonrpc": "2.0", "id": rid, "result": {"configOptions": config_opts()}})
    elif m == "session/set_config_option":
        if params.get("configId") == "model":
            current_model = params.get("value")
        elif params.get("configId") == "reasoning_effort":
            current_effort = params.get("value")
        send({"jsonrpc": "2.0", "id": rid, "result": {"configOptions": config_opts()}})
    else:
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
"#;
    fs::write(&script, body).unwrap();

    // 1. Create without explicit effort dynamically applies default "high" against Grok thought_levels.
    let grok = AcpRuntimeAdapter::new(
        GrokDialect,
        AcpLaunchConfig::new(
            vec![
                "python3".into(),
                script.display().to_string(),
                "agent".into(),
            ],
            "http://127.0.0.1:9081",
        ),
    )
    .with_effort_resolver(Arc::new(|_| None));
    let created = grok
        .create_session("/tmp", Some("grok-4"), None)
        .await
        .unwrap();
    assert_eq!(created.reasoning_effort.as_deref(), Some("high"));
    grok.close_session(&created.id).await.unwrap();

    // 2. Resume prioritizes stored effort ("medium") over configured ("low") / default ("high").
    let grok_with_cfg = AcpRuntimeAdapter::new(
        GrokDialect,
        AcpLaunchConfig::new(
            vec![
                "python3".into(),
                script.display().to_string(),
                "agent".into(),
            ],
            "http://127.0.0.1:9081",
        ),
    )
    .with_effort_resolver(Arc::new(|_| Some("low".into())));
    let resumed = grok_with_cfg
        .resume_session_info_with_effort(&created.id, "/tmp", Some("medium"))
        .await
        .unwrap();
    assert_eq!(resumed.reasoning_effort.as_deref(), Some("medium"));
    grok_with_cfg.close_session(&created.id).await.unwrap();

    // 3. Unsupported stored effort ("ultra") falls back to configured ("low") and never blocks resume.
    let degraded = grok_with_cfg
        .resume_session_info_with_effort(&created.id, "/tmp", Some("ultra"))
        .await
        .unwrap();
    assert_eq!(degraded.reasoning_effort.as_deref(), Some("low"));
    grok_with_cfg.shutdown().await;
    grok.shutdown().await;
}

#[tokio::test]
async fn acp_direct_mode_switches_prompt_keeps_mcp_and_omits_delivery_footer() {
    let dir = tempdir().unwrap();
    let capture_path = dir.path().join("captured.jsonl");
    let script = dir.path().join("stub_prompt_mode.py");
    let capture_escaped = capture_path.display().to_string();
    fs::write(
        &script,
        format!(
            r#"import json, sys, uuid
log_path = {capture_escaped:?}
for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    rid = msg.get("id")
    method = msg.get("method")
    params = msg.get("params") or {{}}
    if method == "initialize":
        resp = {{"protocolVersion": 1, "agentCapabilities": {{}}}}
    elif method == "session/new":
        resp = {{"sessionId": str(uuid.uuid4())}}
    elif method == "session/resume":
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps({{"method": method, "params": params}}) + "\n")
        resp = {{"configOptions": []}}
    elif method == "session/prompt":
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps({{"method": method, "params": params}}) + "\n")
        resp = {{"stopReason": "end_turn"}}
    else:
        resp = {{}}
    if rid is not None:
        sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": rid, "result": resp}}) + "\n")
        sys.stdout.flush()
"#
        ),
    )
    .unwrap();

    // Antigravity: Direct mode injects CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND into systemPrompt.append.
    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script.display().to_string()],
            "http://127.0.0.1:9081",
        ),
    );
    let agy_session = agy
        .create_session_with_options(
            "/chats",
            None,
            None,
            crate::traits::SessionCreateOptions::direct(),
        )
        .await
        .unwrap();
    let mut agy_req = make_req(&agy_session.id, 1, "你好直聊");
    agy_req.prompt_mode = crate::traits::PromptMode::Direct;
    agy_req.direct_context_header = Some("[ref] room:R1 channel:C1".into());
    agy.deliver(&agy_req).await.unwrap();
    for _ in 0..50 {
        let count = fs::read_to_string(&capture_path)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains("\"session/prompt\""))
            .count();
        if count >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    agy.shutdown().await;

    // Grok: Direct mode injects CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND into _meta.rules.
    let grok = AcpRuntimeAdapter::new(
        GrokDialect,
        AcpLaunchConfig::new(
            vec![
                "python3".into(),
                script.display().to_string(),
                "agent".into(),
            ],
            "http://127.0.0.1:9081",
        ),
    );
    let grok_session = grok
        .create_session_with_options(
            "/chats",
            None,
            None,
            crate::traits::SessionCreateOptions::direct(),
        )
        .await
        .unwrap();
    let mut grok_req = make_req(&grok_session.id, 2, "你好 Grok");
    grok_req.prompt_mode = crate::traits::PromptMode::Direct;
    grok.deliver(&grok_req).await.unwrap();
    for _ in 0..50 {
        let count = fs::read_to_string(&capture_path)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains("\"session/prompt\""))
            .count();
        if count >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    grok.shutdown().await;

    // Grok collaboration mode still keeps CONFLUA_SYSTEM_PROMPT_APPEND and footer.
    let grok_collab = AcpRuntimeAdapter::new(
        GrokDialect,
        AcpLaunchConfig::new(
            vec![
                "python3".into(),
                script.display().to_string(),
                "agent".into(),
            ],
            "http://127.0.0.1:9081",
        ),
    );
    let grok_collab_session = grok_collab
        .create_session("/tmp", None, None)
        .await
        .unwrap();
    grok_collab
        .deliver(&make_req(&grok_collab_session.id, 3, "协作消息"))
        .await
        .unwrap();
    for _ in 0..50 {
        let count = fs::read_to_string(&capture_path)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains("\"session/prompt\""))
            .count();
        if count >= 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    grok_collab.shutdown().await;

    let logged: Vec<Value> = fs::read_to_string(&capture_path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    let resumes: Vec<&Value> = logged
        .iter()
        .filter(|v| v["method"] == "session/resume")
        .collect();
    assert_eq!(resumes.len(), 3);

    // Antigravity direct resume keeps MCP and uses direct prompt.
    let agy_resume = &resumes[0]["params"];
    assert_eq!(agy_resume["mcpServers"][0]["name"], "conflua");
    assert_eq!(
        agy_resume["_meta"]["antigravity"]["systemPrompt"]["append"],
        crate::traits::CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND
    );

    // Grok direct resume keeps MCP and uses direct prompt.
    let grok_resume = &resumes[1]["params"];
    assert_eq!(grok_resume["mcpServers"][0]["name"], "conflua");
    assert_eq!(
        grok_resume["_meta"]["rules"],
        crate::traits::CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND
    );

    // Grok collaboration resume keeps original CONFLUA_SYSTEM_PROMPT_APPEND.
    let grok_collab_resume = &resumes[2]["params"];
    assert_eq!(grok_collab_resume["mcpServers"][0]["name"], "conflua");
    assert_eq!(
        grok_collab_resume["_meta"]["rules"],
        crate::traits::CONFLUA_SYSTEM_PROMPT_APPEND
    );

    let prompts: Vec<&Value> = logged
        .iter()
        .filter(|v| v["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 3);
    assert_eq!(
        prompts[0]["params"]["prompt"][0]["text"],
        "[ref] room:R1 channel:C1\n\n你好直聊"
    );
    assert_eq!(prompts[1]["params"]["prompt"][0]["text"], "你好 Grok");
    assert!(prompts[2]["params"]["prompt"][0]["text"]
        .as_str()
        .unwrap()
        .contains("channelId:c1 messageSeq:3"));
}

#[tokio::test]
async fn close_session_on_removal_skips_offline_spawn_and_closes_live_worker() {
    let dir = tempdir().unwrap();
    let calls_path = dir.path().join("removal_calls.jsonl");
    let script = dir.path().join("stub_removal_acp.py");
    let body = format!(
        r#"import json, sys
from pathlib import Path
CALLS = Path({calls:?})
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    with CALLS.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps({{"method": method, "params": params}}) + "\n")
    if method == "initialize":
        result = {{"protocolVersion": 1}}
    elif method == "session/list":
        result = {{"sessions": [{{"sessionId": "s-1", "title": "Live", "cwd": "/tmp"}}]}}
    elif method == "session/resume":
        result = {{"configOptions": []}}
    else:
        result = {{}}
    if req_id is not None:
        sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": req_id, "result": result}}) + "\n")
        sys.stdout.flush()
"#,
        calls = calls_path.to_string_lossy(),
    );
    fs::write(&script, body).unwrap();

    let activity_hits = Arc::new(AtomicUsize::new(0));
    let hits_cb = Arc::clone(&activity_hits);
    let agy = AcpRuntimeAdapter::new(
        AntigravityDialect,
        AcpLaunchConfig::new(
            vec!["python3".into(), script.display().to_string()],
            "http://127.0.0.1:9081",
        ),
    )
    .with_activity_callback(Arc::new(move |_| {
        hits_cb.fetch_add(1, Ordering::SeqCst);
    }));

    // Warm summary cache so we can verify offline removal preserves it.
    let cache_key = Some("/tmp".to_string());
    let listed = agy.list_sessions(Some("/tmp")).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert!(agy.cached_session_list(&cache_key).is_some());
    let calls_after_list = read_logged_calls(&calls_path).len();

    // 1. Offline session removal must not spawn a subprocess, invalidate cache, or notify activity.
    agy.close_session_on_removal("offline-missing")
        .await
        .unwrap();
    assert_eq!(read_logged_calls(&calls_path).len(), calls_after_list);
    assert!(agy.cached_session_list(&cache_key).is_some());
    assert_eq!(activity_hits.load(Ordering::SeqCst), 0);

    // 2. Explicit close_session keeps existence check and returns SessionUnavailable.
    let explicit_err = agy.close_session("offline-missing").await.unwrap_err();
    assert!(matches!(
        explicit_err,
        RuntimeError::SessionUnavailable { .. }
    ));
    assert!(agy.cached_session_list(&cache_key).is_some());

    // 3. Live worker removal closes remotely (case-insensitively), invalidates cache, and notifies.
    agy.open_session("s-1", "/tmp").await.unwrap();
    let _ = agy.list_sessions(Some("/tmp")).await.unwrap();
    assert!(agy.cached_session_list(&cache_key).is_some());
    activity_hits.store(0, Ordering::SeqCst);

    agy.close_session_on_removal("S-1").await.unwrap();
    assert_eq!(agy.session_presence("s-1").0, SessionStatus::Offline);
    assert!(agy.cached_session_list(&cache_key).is_none());
    assert!(activity_hits.load(Ordering::SeqCst) >= 1);
    assert!(read_logged_calls(&calls_path).iter().any(|c| {
        c.get("method").and_then(Value::as_str) == Some("session/close")
            && c["params"]["sessionId"].as_str() == Some("s-1")
    }));

    // 4. Grok offline fast path also spawns zero subprocesses.
    let calls_before_grok = read_logged_calls(&calls_path).len();
    let grok = AcpRuntimeAdapter::new(
        GrokDialect,
        AcpLaunchConfig::new(
            vec![
                "python3".into(),
                script.display().to_string(),
                "agent".into(),
            ],
            "http://127.0.0.1:9081",
        ),
    );
    grok.close_session_on_removal("grok-offline").await.unwrap();
    assert_eq!(read_logged_calls(&calls_path).len(), calls_before_grok);
}
