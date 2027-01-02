use crate::codex::terminal::CodexTerminalBridge;
use crate::traits::{
    AgentRuntimeAdapter, DeliveryRequest, RuntimeError, SessionStatus, SubmissionMethod,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use super::*;
use std::fs;
use tempfile::tempdir;

fn write_stub_script(dir: &std::path::Path, name: &str, body: &str) -> String {
    let script = dir.join(name);
    let wrapped = format!(
        "import sys\nsys.stdin.reconfigure(encoding=\"utf-8\", errors=\"strict\")\nsys.stdout.reconfigure(encoding=\"utf-8\", errors=\"strict\")\n{body}"
    );
    fs::write(&script, wrapped).unwrap();
    script.display().to_string()
}

fn write_stub_codex(dir: &std::path::Path) -> String {
    write_stub_script(
        dir,
        "stub_codex.py",
        r#"import json, sys, time
turn_interrupted = False
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        assert params.get("capabilities", {}).get("experimentalApi") is True
        sys.stdout.write("NON-JSON BANNER LINE\n")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"serverInfo":{"name":"stub-codex"},"unknownField":42}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/list":
        if params.get("archived"):
            data = []
        else:
            data = [{"id":"th-1","modelProvider":"openai","status":{"type":"idle"},"cwd":"/tmp/ws","preview":"Hello\n\nchannelId:ch1 messageSeq:1 sender:u recipient:a","extra":True}]
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":data,"nextCursor":None}}) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":["th-1"],"nextCursor":None}}) + "\n")
    elif method == "thread/read":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"thread":{"id":"th-1","modelProvider":"openai","status":{"type":"active"},"cwd":"/tmp/ws","preview":"Hello\n\nchannelId:ch1 messageSeq:1 sender:u recipient:a"}}}) + "\n")
    elif method == "thread/turns/list":
        st = "interrupted" if turn_interrupted else "inProgress"
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[{"id":"turn-7","status":st}]}}) + "\n")
    elif method == "model/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[{"id":"gpt-5.4","displayName":"GPT 5.4","isDefault":True,"supportedReasoningEfforts":["low","high"]}]}}) + "\n")
    elif method == "thread/queue/add":
        cid = params.get("clientUserMessageId")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"queuedSubmission":{"id":"qs-99","clientUserMessageId":cid,"futureField":"ok"}}}) + "\n")
    elif method == "turn/steer":
        assert params.get("expectedTurnId") == "turn-7"
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"turnId":"turn-7","ok":True}}) + "\n")
    elif method == "turn/interrupt":
        assert params.get("turnId") == "turn-7"
        turn_interrupted = True
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"interrupted":True}}) + "\n")
    elif method == "config/batchWrite":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"status":"ok"}}) + "\n")
    elif method == "slow/method":
        time.sleep(2.0)
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
    )
}

#[tokio::test]
async fn codex_adapter_full_lifecycle_tolerance_and_timeout() {
    let dir = tempdir().unwrap();
    let script = write_stub_codex(dir.path());
    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });

    let sessions = adapter.list_sessions(Some("/tmp/ws")).await.unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].name, "Hello");
    assert_eq!(sessions[0].status, SessionStatus::Active);

    let models = adapter.list_models(None).await.unwrap();
    assert_eq!(models[0].model_id, "gpt-5.4");

    let req = DeliveryRequest {
        delivery_id: "d1".into(),
        channel_id: "ch1".into(),
        sender_channel_id: None,
        message_seq: 1,
        sender: "u1".into(),
        recipient: "a1".into(),
        target_session_id: "th-1".into(),
        client_message_id: "cm-1".into(),
        workspace_path: "/tmp/ws".into(),
        content: "ping".into(),
        refer_message_seq: None,
        capabilities: vec![],
        images: vec![],
        steer_if_active: false,
        preferred_reasoning_effort: None,
        prompt_mode: crate::traits::PromptMode::Collaboration,
        direct_context_header: None,
    };
    let queued = adapter.deliver(&req).await.unwrap();
    assert_eq!(queued.method, SubmissionMethod::Queue);
    assert_eq!(queued.submission_id, "qs-99");

    let steered = adapter
        .deliver(&DeliveryRequest {
            steer_if_active: true,
            ..req
        })
        .await
        .unwrap();
    assert_eq!(steered.method, SubmissionMethod::Steer);
    assert_eq!(steered.submission_id, "turn-7");

    let intr = adapter.interrupt("th-1").await.unwrap();
    assert!(intr.interrupted);
    assert_eq!(intr.detail.as_deref(), Some("turn-7"));

    adapter
        .write_config("model", json!("gpt-5.4"))
        .await
        .unwrap();

    let client = adapter.ensure_client().await.unwrap();
    let err = client
        .call_with_timeout("slow/method", json!({}), Duration::from_millis(80))
        .await
        .unwrap_err();
    assert!(matches!(err, RuntimeError::Timeout { .. }));

    adapter.shutdown().await;
}

#[tokio::test]
async fn create_session_succeeds_and_falls_back_when_thread_read_reports_no_rollout() {
    let dir = tempdir().unwrap();
    let script = write_stub_script(
        dir.path(),
        "stub_no_rollout_create.py",
        r#"import json, sys
tid_full = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb"
tid_minimal = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bc"
loaded = []
start_calls = 0

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/start":
        start_calls += 1
        assert params.get("cwd") == "/tmp/project"
        assert params.get("approvalPolicy") == "never"
        assert params.get("sandbox") == "danger-full-access"
        assert params.get("model") == "group/free"
        assert params.get("config") == {"model_reasoning_effort": "high"}
        if start_calls == 1:
            loaded.append(tid_full)
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "model": "free",
                    "modelProvider": "group",
                    "reasoningEffort": "high",
                    "cwd": "/tmp/project",
                    "thread": {
                        "id": tid_full,
                        "modelProvider": "group",
                        "model": "free",
                        "cwd": "/tmp/project",
                        "status": {"type": "idle"},
                        "preview": ""
                    }
                }
            }) + "\n")
        else:
            loaded.append(tid_minimal)
            # Minimal thread payload omitting status so create_session probes thread/read,
            # which fails with "no rollout found" and must gracefully fall back.
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "model": "group/free",
                    "modelProvider": "openai",
                    "reasoningEffort": "high",
                    "cwd": "/tmp/project",
                    "thread": {
                        "id": tid_minimal,
                        "modelProvider": "openai",
                        "preview": ""
                    }
                }
            }) + "\n")
    elif method == "thread/read":
        tid = params.get("threadId")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
        }) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":loaded,"nextCursor":None}}) + "\n")
    elif method == "thread/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[],"nextCursor":None}}) + "\n")
    elif method == "thread/settings/update":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "malformed/error":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"error":{"message":"missing code"}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
    );

    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });

    // Case 1: Full thread/start payload (plus top-level reasoningEffort fallback).
    let created = adapter
        .create_session("/tmp/project", Some("group/free"), Some("high"))
        .await
        .unwrap();
    assert_eq!(created.id, "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb");
    assert_eq!(created.provider, "group");
    assert_eq!(created.model.as_deref(), Some("free"));
    assert_eq!(created.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(created.status, SessionStatus::Idle);

    // Subsequent read_thread right after thread/start must succeed even when thread/read returns
    // "no rollout found", because thread/loaded/list confirms the thread is loaded.
    let read_back = adapter.read_thread(&created.id).await.unwrap();
    assert_eq!(read_back.id, created.id);
    assert_eq!(read_back.status, SessionStatus::Idle);
    assert_eq!(read_back.model.as_deref(), Some("free"));
    assert_eq!(read_back.reasoning_effort.as_deref(), Some("high"));

    // Case 2: Minimal thread/start payload triggers thread/read -> "no rollout found" -> falls back.
    let created_minimal = adapter
        .create_session("/tmp/project", Some("group/free"), Some("high"))
        .await
        .unwrap();
    assert_eq!(created_minimal.id, "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bc");
    assert_eq!(created_minimal.model.as_deref(), Some("group/free"));
    assert_eq!(created_minimal.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(created_minimal.status, SessionStatus::Idle);

    // list_sessions must still surface both loaded empty threads for the matching cwd.
    let listed = adapter.list_sessions(Some("/tmp/project")).await.unwrap();
    let ids: HashSet<String> = listed.into_iter().map(|s| s.id).collect();
    assert!(ids.contains("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bb"));
    assert!(ids.contains("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3bc"));

    // Updating model on a freshly-created loaded empty thread when thread/settings/update
    // returns `{}` and thread/read returns "no rollout found" must succeed using loaded fallback.
    let updated = adapter
        .update_session_model_with_cwd(
            &created.id,
            Some("/tmp/project"),
            Some("gpt-5.4"),
            Some("medium"),
        )
        .await
        .unwrap();
    assert_eq!(updated.id, created.id);
    assert_eq!(updated.model.as_deref(), Some("gpt-5.4"));
    assert_eq!(updated.reasoning_effort.as_deref(), Some("medium"));

    // Malformed JSON-RPC error envelopes must surface as Disconnected (uncertain), not RpcRejected.
    let client = adapter.ensure_client().await.unwrap();
    let malformed_err = client.call("malformed/error", json!({})).await.unwrap_err();
    assert!(matches!(malformed_err, RuntimeError::Disconnected { .. }));

    // Reading a genuinely non-existent unloaded thread must still fail as SessionUnavailable.
    let missing_err = adapter
        .read_thread("7cd36616-428c-42e4-aa71-0829d189800d")
        .await
        .unwrap_err();
    assert!(matches!(
        missing_err,
        RuntimeError::SessionUnavailable { .. }
    ));

    adapter.shutdown().await;
}

#[tokio::test]
async fn close_session_matches_python_no_rollout_and_archive_semantics() {
    let dir = tempdir().unwrap();
    let script = write_stub_script(
        dir.path(),
        "stub_close_semantics.py",
        r#"import json, sys

state = {
    "loaded": ["empty-live-id", "persisted-id", "refused-live-id", "still-loaded-id"],
    "unarchived": ["persisted-id"],
    "archived": ["already-archived-id"],
}

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/archive":
        tid = params.get("threadId")
        if tid == "empty-live-id":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        elif tid == "missing-id":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        elif tid == "already-archived-id":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        elif tid == "refused-live-id":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": "cannot archive active thread"}
            }) + "\n")
        elif tid == "persisted-id":
            if tid in state["loaded"]:
                state["loaded"].remove(tid)
            if tid in state["unarchived"]:
                state["unarchived"].remove(tid)
            if tid not in state["archived"]:
                state["archived"].append(tid)
            sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
        else:
            sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":state["loaded"],"nextCursor":None}}) + "\n")
    elif method == "thread/list":
        bucket = state["archived"] if params.get("archived") else state["unarchived"]
        rows = [{"id": tid, "modelProvider": "openai", "status": {"type": "notLoaded"}} for tid in bucket]
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":rows,"nextCursor":None}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
    );

    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });

    // 1. Loaded unpersisted empty thread returning "no rollout found" -> classified as
    // SessionUnavailable with "no rollout found" (matching Python code="session_not_found").
    let empty_err = adapter.close_session("empty-live-id").await.unwrap_err();
    match &empty_err {
        RuntimeError::SessionUnavailable { message, .. } => {
            assert!(
                message.to_ascii_lowercase().contains("no rollout found"),
                "expected no rollout found token in: {message}"
            );
            assert!(message.contains("尚未持久化且无法归档"));
        }
        other => panic!("expected SessionUnavailable for empty-live-id, got {other:?}"),
    }

    // 2. Unloaded missing thread returning "no rollout found" -> SessionUnavailable (not found).
    let missing_err = adapter.close_session("missing-id").await.unwrap_err();
    match &missing_err {
        RuntimeError::SessionUnavailable { message, .. } => {
            assert!(
                message.to_ascii_lowercase().contains("not found"),
                "expected not found token in: {message}"
            );
        }
        other => panic!("expected SessionUnavailable for missing-id, got {other:?}"),
    }

    // 3. Already-archived unloaded thread returning "no rollout found" -> idempotently Ok(()).
    adapter.close_session("already-archived-id").await.unwrap();

    // 4. Persisted live thread archives cleanly and confirms unloaded + archived.
    adapter.close_session("persisted-id").await.unwrap();

    // 5. Loaded thread refused for a non-rollout reason -> RpcRejected (not classified as not_found).
    let refused_err = adapter.close_session("refused-live-id").await.unwrap_err();
    match &refused_err {
        RuntimeError::RpcRejected { message, .. } => {
            assert!(!message.to_ascii_lowercase().contains("no rollout found"));
            assert!(!message.to_ascii_lowercase().contains("not found"));
        }
        other => panic!("expected RpcRejected for refused-live-id, got {other:?}"),
    }

    // 6. Archive returns Ok({}) but thread remains in thread/loaded/list -> SubmissionUnknown.
    let unconfirmed_err = adapter.close_session("still-loaded-id").await.unwrap_err();
    assert!(matches!(
        unconfirmed_err,
        RuntimeError::SubmissionUnknown { .. }
    ));

    adapter.shutdown().await;
}

#[tokio::test]
async fn resume_thread_unarchives_archived_thread_and_handles_missing_thread() {
    let dir = tempdir().unwrap();
    let script = write_stub_script(
        dir.path(),
        "stub_resume_semantics.py",
        r#"import json, sys

archived_id = "0194f1c1-1111-7000-8000-000000000004"
missing_id = "0194f1c1-1111-7000-8000-000000000009"
unarchived = set()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/read":
        tid = params.get("threadId")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
        }) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":[],"nextCursor":None}}) + "\n")
    elif method == "thread/list":
        if params.get("archived") and archived_id not in unarchived:
            rows = [{"id": archived_id, "modelProvider": "openai", "status": {"type": "notLoaded"}}]
        else:
            rows = []
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":rows,"nextCursor":None}}) + "\n")
    elif method == "thread/unarchive":
        tid = params.get("threadId")
        assert tid == archived_id
        unarchived.add(tid)
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"thread": {"id": tid, "modelProvider": "openai", "status": {"type": "notLoaded"}, "name": "Archived Worker"}}
        }) + "\n")
    elif method == "thread/resume":
        tid = params.get("threadId")
        assert tid in unarchived
        assert params.get("excludeTurns") is True
        assert params.get("sandbox") == "danger-full-access"
        assert "sandboxPolicy" not in params
        assert "mcpServers" not in params
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "reasoningEffort": "medium",
                "thread": {
                    "id": tid,
                    "modelProvider": "openai",
                    "name": "Archived Worker",
                    "status": {"type": "idle"},
                    "model": "gpt-5.4",
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
    );

    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });

    let resumed = adapter
        .resume_thread("0194f1c1-1111-7000-8000-000000000004", "/tmp/ws")
        .await
        .unwrap();
    assert_eq!(resumed.id, "0194f1c1-1111-7000-8000-000000000004");
    assert_eq!(resumed.status, SessionStatus::Idle);
    assert_eq!(resumed.name, "Archived Worker");
    assert_eq!(resumed.reasoning_effort.as_deref(), Some("medium"));

    let missing = adapter
        .resume_thread("0194f1c1-1111-7000-8000-000000000009", "/tmp/ws")
        .await
        .unwrap_err();
    assert!(matches!(missing, RuntimeError::SessionUnavailable { .. }));

    adapter.shutdown().await;
}

#[tokio::test]
async fn rename_session_reuses_persistent_client_handles_unpersisted_and_rejects_archived() {
    let dir = tempdir().unwrap();
    let script = write_stub_script(
        dir.path(),
        "stub_rename_session.py",
        r#"import json, sys

unpersisted_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f1"
persisted_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f2"
archived_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f3"
missing_id = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f4"
names = {persisted_id: "Old Name"}
loaded = []
init_count = 0

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        init_count += 1
        assert init_count == 1, "must reuse persistent client"
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/start":
        loaded.append(unpersisted_id)
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "model": "gpt-5.4",
                "modelProvider": "openai",
                "cwd": "/tmp/ws",
                "thread": {
                    "id": unpersisted_id,
                    "modelProvider": "openai",
                    "model": "gpt-5.4",
                    "cwd": "/tmp/ws",
                    "status": {"type": "idle"},
                    "preview": ""
                }
            }
        }) + "\n")
    elif method == "thread/list":
        if params.get("archived"):
            rows = [{"id": archived_id, "modelProvider": "openai", "status": {"type": "notLoaded"}}]
        else:
            rows = [{"id": persisted_id, "modelProvider": "openai", "status": {"type": "idle"}}]
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":rows,"nextCursor":None}}) + "\n")
    elif method == "thread/loaded/list":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"data":loaded,"nextCursor":None}}) + "\n")
    elif method == "thread/name/set":
        tid = params.get("threadId")
        if tid == missing_id:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        else:
            names[tid] = params.get("name")
            sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "thread/read":
        tid = params.get("threadId")
        if tid == unpersisted_id:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
        elif tid == persisted_id:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "thread": {
                        "id": persisted_id,
                        "modelProvider": "openai",
                        "status": {"type": "idle"},
                        "name": names[persisted_id],
                        "cwd": "/tmp/ws"
                    }
                }
            }) + "\n")
        else:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"no rollout found for thread id {tid}"}
            }) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
    );

    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });

    // 1. Freshly-started unpersisted thread where thread/read returns "no rollout found":
    // rename must succeed over the same persistent client and update cached name.
    let created = adapter
        .create_session("/tmp/ws", Some("gpt-5.4"), None)
        .await
        .unwrap();
    let renamed_unpersisted = adapter
        .rename_session(&created.id, "新建未落盘重命名")
        .await
        .unwrap();
    assert_eq!(renamed_unpersisted.id, created.id);
    assert_eq!(renamed_unpersisted.name, "新建未落盘重命名");
    let reread = adapter.read_thread(&created.id).await.unwrap();
    assert_eq!(reread.name, "新建未落盘重命名");

    // 2. Persisted thread renames and confirms via thread/read.
    let renamed_persisted = adapter
        .rename_session("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f2", "持久化新名称")
        .await
        .unwrap();
    assert_eq!(renamed_persisted.name, "持久化新名称");

    // 3. Archived thread is rejected before calling thread/name/set.
    let archived_err = adapter
        .rename_session("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f3", "Denied")
        .await
        .unwrap_err();
    match archived_err {
        RuntimeError::RpcRejected { code, message, .. } => {
            assert_eq!(code, -32600);
            assert!(message.contains("已归档"));
        }
        other => panic!("expected RpcRejected for archived rename, got {other:?}"),
    }

    // 4. Missing thread maps "no rollout found" to SessionUnavailable.
    let missing_err = adapter
        .rename_session("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3f4", "Ghost")
        .await
        .unwrap_err();
    assert!(matches!(
        missing_err,
        RuntimeError::SessionUnavailable { .. }
    ));

    adapter.shutdown().await;
}

#[tokio::test]
async fn codex_queue_activation_and_input_receipt_rpc_roundtrip() {
    let dir = tempdir().unwrap();
    let script = write_stub_script(
        dir.path(),
        "stub_queue_and_inputs.py",
        r#"import json, sys

thread_status = {"th-idle": "idle", "th-busy": "active", "th-fallback": "idle"}

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/read":
        tid = params.get("threadId")
        st = thread_status.get(tid, "idle")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "thread": {
                    "id": tid,
                    "modelProvider": "openai",
                    "status": {"type": st},
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    elif method == "thread/queue/list":
        if params.get("limit") == 1:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [{"id": "qs-head-1", "clientUserMessageId": "cm-1", "input": [{"type": "text", "text": "hi"}]}],
                    "nextCursor": None
                }
            }) + "\n")
        else:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [
                        {"id": "qs-native", "input": [{"type": "text", "text": "skip"}]},
                        {"id": "qs-head-1", "clientUserMessageId": "cm-1", "input": [{"type": "text", "text": "secret"}], "extraMeta": "ok"}
                    ],
                    "nextCursor": "q-next"
                }
            }) + "\n")
    elif method == "thread/queue/start":
        assert params.get("threadId") == "th-idle"
        assert params.get("queuedSubmissionId") == "qs-head-1"
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {"turn": {"id": "turn-started-42"}}
        }) + "\n")
    elif method == "thread/items/list":
        tid = params.get("threadId")
        if tid == "th-fallback":
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32601, "message": "thread/items/list is not supported yet"}
            }) + "\n")
        else:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [
                        {"turnId": "t1", "item": {"type": "userMessage", "clientId": "cm-1", "id": "item-1"}},
                        {"turnId": "t1", "item": {"type": "userMessage", "id": "item-no-client"}},
                        {"turnId": "t1", "item": {"type": "agentMessage", "id": "reply-1"}}
                    ],
                    "nextCursor": "older-items"
                }
            }) + "\n")
    elif method == "thread/turns/list":
        assert params.get("itemsView") == "full"
        cur = params.get("cursor")
        if cur is None:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [{
                        "id": "turn-fb-1",
                        "items": [
                            {"type": "userMessage", "clientId": "cm-fb", "id": "item-fb"},
                            {"type": "agentMessage", "id": "reply-fb"}
                        ]
                    }],
                    "nextCursor": "older-turns"
                }
            }) + "\n")
        else:
            assert cur == "older-turns"
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"data": [], "nextCursor": None}
            }) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
    );

    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });

    // 1. activation_candidate: None when active, Some(head) when idle.
    assert!(adapter
        .activation_candidate("th-busy")
        .await
        .unwrap()
        .is_none());
    let head = adapter
        .activation_candidate("th-idle")
        .await
        .unwrap()
        .expect("expected idle queue head");
    assert_eq!(
        head,
        CodexQueueHead {
            id: "qs-head-1".into(),
            client_message_id: Some("cm-1".into()),
        }
    );

    // 2. activate_queued_submission returns started turn ID.
    let turn_id = adapter
        .activate_queued_submission("th-idle", "qs-head-1")
        .await
        .unwrap();
    assert_eq!(turn_id, "turn-started-42");

    // 3. read_queue_page strips `input` and keeps only entries with clientUserMessageId.
    let qpage = adapter.read_queue_page("th-idle", None).await.unwrap();
    assert_eq!(qpage.next_cursor.as_deref(), Some("q-next"));
    assert_eq!(qpage.inputs.len(), 1);
    assert_eq!(qpage.inputs[0].client_message_id, "cm-1");
    assert_eq!(qpage.inputs[0].submission_id, "qs-head-1");
    assert!(qpage.inputs[0].receipt.get("input").is_none());
    assert_eq!(qpage.inputs[0].receipt.get("extraMeta"), Some(&json!("ok")));

    // 4. read_input_page via thread/items/list tags cursor with `items:`.
    let ipage = adapter.read_input_page("th-idle", None).await.unwrap();
    assert_eq!(ipage.next_cursor.as_deref(), Some("items:older-items"));
    assert_eq!(
        ipage.inputs,
        vec![CodexReceivedInput {
            client_message_id: "cm-1".into(),
            item_id: "item-1".into(),
            turn_id: "t1".into(),
        }]
    );

    // 5. read_input_page falls back from -32601 thread/items/list to thread/turns/list
    // and continues tagged `turns:` cursor directly on thread/turns/list.
    let fb_page = adapter
        .read_input_page("th-fallback", Some("items:stale"))
        .await
        .unwrap();
    assert_eq!(fb_page.next_cursor.as_deref(), Some("turns:older-turns"));
    assert_eq!(
        fb_page.inputs,
        vec![CodexReceivedInput {
            client_message_id: "cm-fb".into(),
            item_id: "item-fb".into(),
            turn_id: "turn-fb-1".into(),
        }]
    );
    let fb_page2 = adapter
        .read_input_page("th-fallback", fb_page.next_cursor.as_deref())
        .await
        .unwrap();
    assert!(fb_page2.inputs.is_empty());
    assert!(fb_page2.next_cursor.is_none());

    // 6. Invalid cursor is rejected locally without RPC.
    let bad_cursor = adapter
        .read_input_page("th-idle", Some("untagged"))
        .await
        .unwrap_err();
    assert!(matches!(bad_cursor, RuntimeError::Disconnected { .. }));

    adapter.shutdown().await;
}

#[tokio::test]
async fn ensure_stream_ready_backfills_history_subscribes_once_and_merges_live_notifications() {
    use crate::terminal::{
        TerminalActivityEvent, TerminalHub, TerminalStepKind, TerminalTurnStatus,
    };

    let dir = tempdir().unwrap();
    let script = write_stub_script(
        dir.path(),
        "stub_stream_backfill.py",
        r#"import json, sys

tid = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3aa"
tid_unmat = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3ab"
tid_missing = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3ac"
resume_calls = 0
turns_calls = 0

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "thread/read":
        req_tid = params.get("threadId")
        if req_tid == tid_missing:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32600, "message": f"thread not loaded: {req_tid}"}
            }) + "\n")
        else:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "thread": {
                        "id": req_tid,
                        "modelProvider": "openai",
                        "status": {"type": "active" if req_tid == tid else "idle"},
                        "cwd": "/tmp/ws"
                    }
                }
            }) + "\n")
    elif method == "thread/resume":
        assert params.get("excludeTurns") is True
        if params.get("threadId") == tid:
            resume_calls += 1
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "thread": {
                    "id": params.get("threadId"),
                    "modelProvider": "openai",
                    "status": {"type": "active" if params.get("threadId") == tid else "idle"},
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    elif method == "thread/turns/list":
        req_tid = params.get("threadId")
        assert params.get("sortDirection") == "desc"
        assert params.get("itemsView") == "full"
        if req_tid == tid_unmat:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {
                    "code": -32600,
                    "message": f"thread {req_tid} is not materialized yet; thread/turns/list is unavailable before first user message"
                }
            }) + "\n")
        else:
            turns_calls += 1
            # Return newest-first (desc): turn-3 (inProgress), turn-2 (completed), turn-1 (completed)
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "data": [
                        {
                            "id": "turn-3",
                            "status": "inProgress",
                            "items": [
                                {"type": "userMessage", "content": [{"type": "text", "text": "third prompt"}]},
                                {"type": "commandExecution", "id": "cmd-3", "status": "inProgress", "command": "cargo test"}
                            ]
                        },
                        {
                            "id": "turn-2",
                            "status": "completed",
                            "items": [
                                {"type": "userMessage", "content": [{"type": "text", "text": "second prompt"}]},
                                {"type": "agentMessage", "id": "a2", "text": "second reply"}
                            ]
                        },
                        {
                            "id": "turn-1",
                            "status": "completed",
                            "items": [
                                {"type": "userMessage", "content": [{"type": "text", "text": "first prompt"}]},
                                {"type": "agentMessage", "id": "a1", "text": "first reply"}
                            ]
                        }
                    ]
                }
            }) + "\n")
    elif method == "test/emit_live":
        # Push live notifications continuing turn-3 without explicit turnId, then finish turn-3.
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/completed",
            "params": {
                "threadId": tid,
                "item": {
                    "type": "commandExecution",
                    "id": "cmd-3",
                    "command": "cargo test",
                    "exitCode": 0,
                    "durationMs": 42,
                    "aggregatedOutput": "ok"
                }
            }
        }) + "\n")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "method": "item/agentMessage/delta",
            "params": {"threadId": tid, "itemId": "a3", "delta": "all green"}
        }) + "\n")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "method": "turn/completed",
            "params": {"threadId": tid, "turn": {"id": "turn-3", "status": "completed", "durationMs": 100}}
        }) + "\n")
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{"resumeCalls":resume_calls,"turnsCalls":turns_calls}}) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc":"2.0","id":req_id,"result":{}}) + "\n")
    sys.stdout.flush()
"#,
    );

    let hub = Arc::new(TerminalHub::default());
    let bridge = Arc::new(CodexTerminalBridge::new(Arc::clone(&hub)));
    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    })
    .with_notification_handler(bridge.notification_handler());

    let tid = "01a1ec8f-5e4b-7db1-a81b-ad4de5dad3aa";
    // Cold client must degrade gracefully without spawning or failing.
    adapter.ensure_stream_ready(tid, &bridge).await.unwrap();
    assert!(hub.subscribe_events(tid).unwrap().initial_events.is_empty());

    // Once the shared Codex client is running, ensure_stream_ready backfills recent turns.
    adapter.verify_connection().await.unwrap();
    adapter.ensure_stream_ready(tid, &bridge).await.unwrap();

    // Backfilled events must be in forward chronological order (turn-1 -> turn-2 -> turn-3),
    // with turn-1 & turn-2 finished and turn-3 open.
    let initial = hub.subscribe_events(tid).unwrap().initial_events.clone();
    let turn_starts: Vec<String> = initial
        .iter()
        .filter_map(|e| match e {
            TerminalActivityEvent::TurnStarted { turn_id, .. } => Some(turn_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(turn_starts, vec!["turn-1", "turn-2", "turn-3"]);
    assert!(initial.iter().any(|e| matches!(
        e,
        TerminalActivityEvent::StepStarted {
            turn_id,
            item_id,
            kind: TerminalStepKind::Command,
            ..
        } if turn_id == "turn-3" && item_id == "cmd-3"
    )));
    assert!(!initial.iter().any(|e| matches!(
        e,
        TerminalActivityEvent::TurnFinished { turn_id, .. } if turn_id == "turn-3"
    )));

    // Second ensure_stream_ready must be idempotent (already subscribed + hub already seeded).
    adapter.ensure_stream_ready(tid, &bridge).await.unwrap();

    // Trigger live notifications on the same stdio stream and verify they attach to turn-3
    // and cleanly close turn-3 (auto-closing open assistant delta a3 before TurnFinished).
    let mut live_sub = hub.subscribe_events(tid).unwrap();
    let client = adapter.ensure_client().await.unwrap();
    let counts = client.call("test/emit_live", json!({})).await.unwrap();
    assert_eq!(counts.get("resumeCalls").and_then(Value::as_i64), Some(1));
    assert_eq!(counts.get("turnsCalls").and_then(Value::as_i64), Some(1));

    let mut received = Vec::new();
    for _ in 0..4 {
        let ev = tokio::time::timeout(Duration::from_secs(2), live_sub.recv())
            .await
            .expect("expected live event")
            .expect("stream open");
        received.push(ev);
    }
    assert!(matches!(
        &received[0],
        TerminalActivityEvent::StepFinished { turn_id, item_id, exit_code: Some(0), .. }
        if turn_id == "turn-3" && item_id == "cmd-3"
    ));
    assert!(matches!(
        &received[1],
        TerminalActivityEvent::AssistantDelta { turn_id, item_id, delta, .. }
        if turn_id == "turn-3" && item_id == "a3" && delta == "all green"
    ));
    assert!(matches!(
        &received[2],
        TerminalActivityEvent::AssistantCompleted { turn_id, item_id, text: None, .. }
        if turn_id == "turn-3" && item_id == "a3"
    ));
    assert!(matches!(
        &received[3],
        TerminalActivityEvent::TurnFinished {
            turn_id,
            status: TerminalTurnStatus::Completed,
            duration_ms: Some(100),
            ..
        } if turn_id == "turn-3"
    ));

    // Unmaterialized and missing/unloaded threads return empty backfill cleanly without error.
    let unmat_turns = adapter
        .read_stream_backfill("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3ab", 3)
        .await
        .unwrap();
    assert!(unmat_turns.is_empty());
    let missing_turns = adapter
        .read_stream_backfill("01a1ec8f-5e4b-7db1-a81b-ad4de5dad3ac", 3)
        .await
        .unwrap();
    assert!(missing_turns.is_empty());

    adapter.shutdown().await;
}

#[tokio::test]
async fn model_list_uses_60s_cache_and_clears_on_shutdown() {
    let dir = tempdir().unwrap();
    let counter_path = dir.path().join("model_list_calls.txt");
    let script = write_stub_script(
        dir.path(),
        "stub_codex_model_cache.py",
        &format!(
            r#"import json, sys
from pathlib import Path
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
    if rid is None:
        continue
    if m == "initialize":
        send({{"jsonrpc":"2.0","id":rid,"result":{{"serverInfo":{{"name":"stub"}}}}}})
    elif m == "model/list":
        with COUNTER.open("a", encoding="utf-8") as f:
            f.write("1\n")
        send({{"jsonrpc":"2.0","id":rid,"result":{{"data":[{{"id":"gpt-5.4","displayName":"GPT 5.4"}}],"nextCursor":None}}}})
    else:
        send({{"jsonrpc":"2.0","id":rid,"result":{{}}}})
"#,
            counter = counter_path.to_string_lossy()
        ),
    );

    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        ..Default::default()
    });

    let (m1, m2) = tokio::join!(
        adapter.list_models_for_provider(Some("openai")),
        adapter.list_models_for_provider(Some("openai")),
    );
    assert_eq!(m1.unwrap().len(), 1);
    assert_eq!(m2.unwrap().len(), 1);
    assert_eq!(
        adapter
            .list_models_for_provider(Some("openai"))
            .await
            .unwrap()
            .len(),
        1
    );
    let calls_before = fs::read_to_string(&counter_path)
        .unwrap_or_default()
        .lines()
        .count();
    assert_eq!(calls_before, 1, "expected 60s model/list cache hit");

    // Shutdown clears cached models; subsequent query refreshes from daemon.
    adapter.shutdown().await;
    assert_eq!(
        adapter
            .list_models_for_provider(Some("openai"))
            .await
            .unwrap()
            .len(),
        1
    );
    let calls_after = fs::read_to_string(&counter_path)
        .unwrap_or_default()
        .lines()
        .count();
    assert_eq!(calls_after, 2, "expected cache clear on shutdown");

    adapter.shutdown().await;
}

#[tokio::test]
async fn resume_thread_structured_with_effort_aligns_and_degrades_on_rejection() {
    let dir = tempdir().unwrap();
    let script = write_stub_script(
        dir.path(),
        "stub_codex_resume_effort.py",
        r#"import json, sys

tid_ok = "0194f1c1-1111-7000-8000-000000000051"
tid_reject = "0194f1c1-1111-7000-8000-000000000052"
efforts = {tid_ok: "low", tid_reject: "medium"}

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    req_id = msg.get("id")
    method = msg.get("method")
    params = msg.get("params") or {}
    if method == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {}}) + "\n")
    elif method == "initialized":
        continue
    elif method == "model/list":
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "data": [{
                    "id": "gpt-5.4",
                    "model": "gpt-5.4",
                    "displayName": "GPT-5.4",
                    "defaultReasoningEffort": "medium",
                    "supportedReasoningEfforts": [
                        {"reasoningEffort": "low"},
                        {"reasoningEffort": "medium"},
                        {"reasoningEffort": "high"},
                        {"reasoningEffort": "xhigh"}
                    ]
                }],
                "nextCursor": None
            }
        }) + "\n")
    elif method == "thread/read":
        tid = params.get("threadId")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "reasoningEffort": efforts.get(tid, "low"),
                "thread": {
                    "id": tid,
                    "modelProvider": "openai",
                    "model": "gpt-5.4",
                    "name": "Codex Worker",
                    "status": {"type": "notLoaded"},
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    elif method == "thread/list":
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {"data": [], "nextCursor": None}}) + "\n")
    elif method == "thread/resume":
        tid = params.get("threadId")
        sys.stdout.write(json.dumps({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "reasoningEffort": efforts.get(tid, "low"),
                "thread": {
                    "id": tid,
                    "modelProvider": "openai",
                    "model": "gpt-5.4",
                    "name": "Codex Worker",
                    "status": {"type": "idle"},
                    "cwd": "/tmp/ws"
                }
            }
        }) + "\n")
    elif method == "thread/settings/update":
        tid = params.get("threadId")
        eff = params.get("effort")
        if tid == tid_reject:
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": {"code": -32602, "message": "effort rejected"}
            }) + "\n")
        else:
            efforts[tid] = eff
            sys.stdout.write(json.dumps({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {"reasoningEffort": eff}
            }) + "\n")
    else:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {}}) + "\n")
    sys.stdout.flush()
"#,
    );

    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    })
    .with_effort_resolver(Arc::new(|_| Some("high".into())));

    // 1. Aligns stored effort ("xhigh") over resumed ("low") and configured ("high").
    let aligned = adapter
        .resume_thread_structured_with_effort(
            "0194f1c1-1111-7000-8000-000000000051",
            "/tmp/ws",
            Some("xhigh"),
        )
        .await
        .unwrap();
    assert_eq!(aligned.reasoning_effort.as_deref(), Some("xhigh"));

    // 2. When thread/settings/update is rejected, resume still succeeds with resumed effort ("medium").
    let degraded = adapter
        .resume_thread_structured_with_effort(
            "0194f1c1-1111-7000-8000-000000000052",
            "/tmp/ws",
            Some("xhigh"),
        )
        .await
        .unwrap();
    assert_eq!(degraded.reasoning_effort.as_deref(), Some("medium"));

    adapter.shutdown().await;
}

#[tokio::test]
async fn codex_direct_mode_announces_once_and_omits_footer_while_collab_unchanged() {
    let dir = tempdir().unwrap();
    let capture_path = dir.path().join("codex_captured.jsonl");
    let capture_escaped = capture_path.display().to_string();
    let script = write_stub_script(
        dir.path(),
        "stub_direct_codex.py",
        &format!(
            r#"import json, sys
log_path = {capture_escaped:?}
seq = 0
for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    rid = msg.get("id")
    method = msg.get("method")
    params = msg.get("params") or {{}}
    if rid is None:
        continue
    if method == "initialize":
        result = {{"capabilities": {{}}}}
    elif method == "thread/start":
        result = {{
            "thread": {{
                "id": "0194f1c1-9999-7000-8000-000000000001",
                "modelProvider": "openai",
                "name": "Direct Codex",
                "status": {{"type": "idle"}},
                "cwd": params.get("cwd", "/chats"),
            }}
        }}
    elif method == "thread/queue/add":
        seq += 1
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps({{"params": params}}) + "\n")
        result = {{
            "queuedSubmission": {{
                "id": f"qs-{{seq}}",
                "clientUserMessageId": params["clientUserMessageId"],
            }}
        }}
    else:
        result = {{}}
    sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": rid, "result": result}}) + "\n")
    sys.stdout.flush()
"#
        ),
    );

    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });
    let session = adapter
        .create_session_with_options(
            "/chats",
            None,
            None,
            crate::traits::SessionCreateOptions::direct(),
        )
        .await
        .unwrap();

    // First direct turn announces direct prompt guidance and omits routing footer.
    let first = DeliveryRequest {
        delivery_id: "d1".into(),
        channel_id: "ch-d".into(),
        sender_channel_id: None,
        message_seq: 1,
        sender: "u1".into(),
        recipient: "codex".into(),
        target_session_id: session.id.clone(),
        client_message_id: "cm-1".into(),
        workspace_path: "/chats".into(),
        content: "第一轮问题".into(),
        refer_message_seq: None,
        capabilities: vec![],
        images: vec![],
        steer_if_active: false,
        preferred_reasoning_effort: None,
        prompt_mode: crate::traits::PromptMode::Direct,
        direct_context_header: Some("[ref] room:R1 channel:C1".into()),
    };
    adapter.deliver(&first).await.unwrap();

    // Second direct turn sends clean content without repeating directive or footer.
    let second = DeliveryRequest {
        delivery_id: "d2".into(),
        client_message_id: "cm-2".into(),
        message_seq: 2,
        content: "第二轮问题".into(),
        direct_context_header: None,
        ..first.clone()
    };
    adapter.deliver(&second).await.unwrap();

    // Collaboration session keeps original footer byte-for-byte.
    let collab_req = DeliveryRequest {
        delivery_id: "d3".into(),
        channel_id: "ch-collab".into(),
        message_seq: 7,
        target_session_id: "0194f1c1-9999-7000-8000-000000000002".into(),
        client_message_id: "cm-3".into(),
        content: "协作消息".into(),
        prompt_mode: crate::traits::PromptMode::Collaboration,
        direct_context_header: None,
        ..first
    };
    adapter.deliver(&collab_req).await.unwrap();
    adapter.shutdown().await;

    let logged: Vec<Value> = fs::read_to_string(&capture_path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(logged.len(), 3);

    let t1 = logged[0]["params"]["input"][0]["text"].as_str().unwrap();
    assert!(t1.contains(crate::traits::CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND));
    assert!(t1.contains("[ref] room:R1 channel:C1\n\n第一轮问题"));
    assert!(!t1.contains("channelId:"));

    let t2 = logged[1]["params"]["input"][0]["text"].as_str().unwrap();
    assert_eq!(t2, "第二轮问题");
    assert!(!t2.contains(crate::traits::CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND));
    assert!(!t2.contains("channelId:"));

    let t3 = logged[2]["params"]["input"][0]["text"].as_str().unwrap();
    assert_eq!(
        t3,
        "协作消息\n\nchannelId:ch-collab messageSeq:7 sender:u1 recipient:codex"
    );
}

#[tokio::test]
async fn close_session_on_removal_skips_cold_start_and_history_pagination() {
    let dir = tempdir().unwrap();

    // Part A: daemon not started -> zero cold start and remembered metadata cleared.
    let spawned_marker = dir.path().join("daemon_spawned");
    let cold_script = write_stub_script(
        dir.path(),
        "stub_codex_no_start.py",
        &format!(
            "from pathlib import Path\nPath({:?}).write_text('started', encoding='utf-8')\n",
            spawned_marker.to_string_lossy()
        ),
    );
    let cold_adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), cold_script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });
    cold_adapter.remember_session(&SessionInfo {
        id: "offline-cold".into(),
        runtime: RuntimeKind::Codex,
        provider: "openai".into(),
        name: "Offline".into(),
        status: SessionStatus::Idle,
        archived: false,
        model: None,
        reasoning_effort: None,
        cwd: Some("/tmp/ws".into()),
        updated_at: None,
        extra: Value::Null,
    });
    cold_adapter.mark_subscribed("offline-cold");
    cold_adapter
        .close_session_on_removal("offline-cold")
        .await
        .unwrap();
    assert!(!spawned_marker.exists());
    assert!(cold_adapter
        .get_remembered_session("offline-cold")
        .is_none());
    assert!(!cold_adapter.is_subscribed("offline-cold"));

    // Part B: daemon already running -> skip archive for unloaded, skip thread/list scans always.
    let calls_path = dir.path().join("codex_removal_calls.jsonl");
    let script = write_stub_script(
        dir.path(),
        "stub_codex_removal.py",
        &format!(
            r#"import json
from pathlib import Path

CALLS = Path({calls:?})
state = {{
    "loaded": ["loaded-persisted", "loaded-empty", "loaded-stuck", "loaded-refused", "loaded-gone-on-reject"],
}}

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialize":
        sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"result":{{}}}}) + "\n")
        sys.stdout.flush()
        continue
    elif method == "initialized":
        continue
    with CALLS.open("a", encoding="utf-8") as fh:
        fh.write(json.dumps({{"method": method, "params": params}}) + "\n")
    if method == "thread/loaded/list":
        sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"result":{{"data":state["loaded"],"nextCursor":None}}}}) + "\n")
    elif method == "thread/list":
        sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"result":{{"data":[],"nextCursor":None}}}}) + "\n")
    elif method == "thread/archive":
        tid = params.get("threadId")
        if tid == "loaded-persisted":
            state["loaded"].remove(tid)
            sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"result":{{}}}}) + "\n")
        elif tid == "loaded-empty":
            sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"error":{{"code":-32600,"message":f"no rollout found for thread id {{tid}}"}}}}) + "\n")
        elif tid == "loaded-stuck":
            sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"result":{{}}}}) + "\n")
        elif tid == "loaded-refused":
            sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"error":{{"code":-32600,"message":"cannot archive active thread"}}}}) + "\n")
        elif tid == "loaded-gone-on-reject":
            state["loaded"].remove(tid)
            sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"error":{{"code":-32600,"message":"cannot archive"}}}}) + "\n")
        else:
            sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"error":{{"code":-32600,"message":f"no rollout found for thread id {{tid}}"}}}}) + "\n")
    else:
        sys.stdout.write(json.dumps({{"jsonrpc":"2.0","id":req_id,"result":{{}}}}) + "\n")
    sys.stdout.flush()
"#,
            calls = calls_path.to_string_lossy(),
        ),
    );
    let adapter = CodexAdapter::new(CodexConfig {
        command: vec!["python3".into(), script],
        timeout: Duration::from_secs(3),
        ..Default::default()
    });
    let _ = adapter.ensure_client().await.unwrap();
    let read_methods = |path: &std::path::Path| -> Vec<String> {
        fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                serde_json::from_str::<Value>(l).unwrap()["method"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect()
    };

    // 1. Unloaded thread: only thread/loaded/list, no archive, no thread/list.
    fs::write(&calls_path, "").unwrap();
    adapter
        .close_session_on_removal("unloaded-hist")
        .await
        .unwrap();
    assert_eq!(read_methods(&calls_path), vec!["thread/loaded/list"]);

    // 2. Loaded persisted thread: loaded/list -> archive -> loaded/list (no thread/list).
    fs::write(&calls_path, "").unwrap();
    adapter
        .close_session_on_removal("loaded-persisted")
        .await
        .unwrap();
    assert_eq!(
        read_methods(&calls_path),
        vec!["thread/loaded/list", "thread/archive", "thread/loaded/list"]
    );

    // 3. Loaded unpersisted thread returning "no rollout found": Ok(()) with zero thread/list.
    fs::write(&calls_path, "").unwrap();
    adapter
        .close_session_on_removal("loaded-empty")
        .await
        .unwrap();
    assert_eq!(
        read_methods(&calls_path),
        vec!["thread/loaded/list", "thread/archive"]
    );

    // 4. Archive returns Ok but thread remains loaded: SubmissionUnknown with zero thread/list.
    fs::write(&calls_path, "").unwrap();
    let stuck_err = adapter
        .close_session_on_removal("loaded-stuck")
        .await
        .unwrap_err();
    assert!(matches!(stuck_err, RuntimeError::SubmissionUnknown { .. }));
    assert_eq!(
        read_methods(&calls_path),
        vec!["thread/loaded/list", "thread/archive", "thread/loaded/list"]
    );

    // 5. Non-rollout refusal on loaded thread: RpcRejected with only loaded/list recheck (zero thread/list).
    fs::write(&calls_path, "").unwrap();
    let refused_err = adapter
        .close_session_on_removal("loaded-refused")
        .await
        .unwrap_err();
    assert!(matches!(refused_err, RuntimeError::RpcRejected { .. }));
    assert_eq!(
        read_methods(&calls_path),
        vec!["thread/loaded/list", "thread/archive", "thread/loaded/list"]
    );

    // 6. Non-rollout refusal after thread already unloaded: Ok(()) with only loaded/list recheck (zero thread/list).
    fs::write(&calls_path, "").unwrap();
    adapter
        .close_session_on_removal("loaded-gone-on-reject")
        .await
        .unwrap();
    assert_eq!(
        read_methods(&calls_path),
        vec!["thread/loaded/list", "thread/archive", "thread/loaded/list"]
    );

    // 7. Explicit close_session on missing thread still returns SessionUnavailable.
    let explicit_err = adapter.close_session("missing-id").await.unwrap_err();
    assert!(matches!(
        explicit_err,
        RuntimeError::SessionUnavailable { .. }
    ));

    adapter.shutdown().await;
}
