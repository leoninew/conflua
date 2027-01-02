use crate::plugin_sync::discover_skills_in_dir;
#[cfg(unix)]
use crate::traits::{DeliveryRequest, SessionStatus};
use crate::traits::{RuntimeError, RuntimeKind};
use conflua_domain::preferences::StoredPreferences;
use std::sync::Arc;
#[cfg(unix)]
use std::time::Duration;

use super::skills::*;
use super::*;
use std::fs;
use tempfile::tempdir;

fn write_skill(root: &std::path::Path, rel: &str, name: &str, desc: &str) {
    let dir = root.join(rel).join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {desc}\n---\nbody\n"),
    )
    .unwrap();
}

#[test]
fn snapshot_adapters_reads_preferences_once_per_call() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let dir = tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);
    let prefs_fn: PreferencesSnapshotFn = Arc::new(move || {
        calls_ref.fetch_add(1, Ordering::SeqCst);
        StoredPreferences::default()
    });
    let mgr = RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
        prefs_fn,
    );

    let _ = mgr.snapshot_adapters();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "snapshot_adapters must invoke prefs_fn only once for all 4 runtimes"
    );
    let _ = mgr.snapshot_adapters();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn multi_runtime_skills_computes_exact_intersection_and_excludes_runtime_exclusive() {
    let dir = tempdir().unwrap();
    let ws = dir.path().join("workspace");
    let home = dir.path().join("home");
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&home).unwrap();

    write_skill(&ws, ".agents/skills", "shared-skill", "shared");
    write_skill(&ws, ".claude/skills", "claude-only", "claude");
    write_skill(&ws, ".codex/skills", "codex-only", "codex");
    write_skill(&home, ".agents/skills", "global-shared", "global");

    let ws_str = ws.to_string_lossy().to_string();

    // Single runtime: claude sees shared + claude-only + global-shared
    let claude_names: Vec<String> =
        discover_channel_skills_impl(&ws_str, &[RuntimeKind::Claude], Some(&home), false)
            .into_iter()
            .map(|s| s.name)
            .collect();
    assert_eq!(
        claude_names,
        vec!["claude-only", "shared-skill", "global-shared"]
    );

    // Single runtime: codex sees shared + codex-only + global-shared
    let codex_names: Vec<String> =
        discover_channel_skills_impl(&ws_str, &[RuntimeKind::Codex], Some(&home), false)
            .into_iter()
            .map(|s| s.name)
            .collect();
    assert_eq!(
        codex_names,
        vec!["codex-only", "shared-skill", "global-shared"]
    );

    // Intersection: claude ∩ codex excludes both claude-only and codex-only
    let both_names: Vec<String> = discover_channel_skills_impl(
        &ws_str,
        &[RuntimeKind::Claude, RuntimeKind::Codex],
        Some(&home),
        false,
    )
    .into_iter()
    .map(|s| s.name)
    .collect();
    assert_eq!(both_names, vec!["shared-skill", "global-shared"]);

    // Empty runtimes fallback includes workspace .agents/skills and excludes runtime-exclusive
    let fallback_names: Vec<String> =
        discover_channel_skills_impl(&ws_str, &[], Some(&home), false)
            .into_iter()
            .map(|s| s.name)
            .collect();
    assert!(fallback_names.contains(&"shared-skill".to_string()));
    assert!(!fallback_names.contains(&"claude-only".to_string()));
    assert!(!fallback_names.contains(&"codex-only".to_string()));
}

#[test]
fn discover_claude_plugins_prefers_directory_marketplace_live_folder_over_stale_cache() {
    let dir = tempdir().unwrap();
    let claude_home = dir.path().join(".claude");
    let plugins_dir = claude_home.join("plugins");
    fs::create_dir_all(&plugins_dir).unwrap();

    // 1. Stale cache dir (0.192.4) with old specflow skill.
    let stale_cache = plugins_dir
        .join("cache")
        .join("conflua-local")
        .join("conflua")
        .join("0.192.4");
    write_skill(&stale_cache, "skills", "specflow", "stale cache skill");

    // 2. Live directory marketplace for conflua (resolved via entryDeclarations.relativeSource).
    let live_conflua_mp = dir.path().join("conflua-stage");
    write_skill(
        &live_conflua_mp.join("plugins").join("conflua"),
        "skills",
        "flow",
        "live flow skill",
    );

    // 3. Live directory marketplace for dbtalk (resolved via .claude-plugin/marketplace.json).
    let live_dbtalk_mp = dir.path().join("dbtalk-repo");
    fs::create_dir_all(live_dbtalk_mp.join(".claude-plugin")).unwrap();
    fs::write(
        live_dbtalk_mp
            .join(".claude-plugin")
            .join("marketplace.json"),
        serde_json::to_string(&serde_json::json!({
            "name": "dbtalk-local",
            "plugins": [{ "name": "dbtalk", "source": "./plugins/dbtalk" }]
        }))
        .unwrap(),
    )
    .unwrap();
    write_skill(
        &live_dbtalk_mp.join("plugins").join("dbtalk"),
        "skills",
        "dbtalk",
        "live dbtalk skill",
    );
    let stale_dbtalk_cache = plugins_dir
        .join("cache")
        .join("dbtalk-local")
        .join("dbtalk")
        .join("0.0.1");
    write_skill(&stale_dbtalk_cache, "skills", "legacy-db", "old dbtalk");

    // 4. GitHub marketplace plugin falls back to installPath.
    let gh_cache = plugins_dir
        .join("cache")
        .join("official")
        .join("helper")
        .join("1.0.0");
    write_skill(&gh_cache, "skills", "gh-skill", "github cached skill");

    // 5. Traversal relativeSource must fall back safely to installPath instead of escaping root.
    let escape_cache = plugins_dir
        .join("cache")
        .join("conflua-local")
        .join("escape")
        .join("1.0.0");
    write_skill(&escape_cache, "skills", "safe-fallback", "safe fallback");

    fs::write(
        plugins_dir.join("known_marketplaces.json"),
        serde_json::to_string(&serde_json::json!({
            "conflua-local": {
                "source": { "source": "directory", "path": live_conflua_mp },
                "installLocation": live_conflua_mp
            },
            "dbtalk-local": {
                "source": { "source": "directory", "path": live_dbtalk_mp },
                "installLocation": live_dbtalk_mp
            },
            "official": {
                "source": { "source": "github", "repo": "example/official" },
                "installLocation": plugins_dir.join("marketplaces").join("official")
            }
        }))
        .unwrap(),
    )
    .unwrap();

    fs::write(
        plugins_dir.join("installed_plugins.json"),
        serde_json::to_string(&serde_json::json!({
            "version": 2,
            "plugins": {
                "conflua@conflua-local": [{
                    "scope": "user",
                    "installPath": stale_cache,
                    "version": "0.192.4",
                    "entryDeclarations": {
                        "strict": true,
                        "relativeSource": "./plugins/conflua"
                    }
                }],
                "dbtalk@dbtalk-local": [{
                    "scope": "user",
                    "installPath": stale_dbtalk_cache,
                    "version": "0.0.1"
                }],
                "helper@official": [{
                    "scope": "user",
                    "installPath": gh_cache,
                    "version": "1.0.0"
                }],
                "escape@conflua-local": [{
                    "scope": "user",
                    "installPath": escape_cache,
                    "version": "1.0.0",
                    "entryDeclarations": {
                        "relativeSource": "../../outside"
                    }
                }]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let names: Vec<String> = discover_claude_plugins(&claude_home)
        .into_iter()
        .map(|s| s.option.name)
        .collect();
    assert!(names.contains(&"conflua:flow".to_string()), "got {names:?}");
    assert!(
        !names.contains(&"conflua:specflow".to_string()),
        "stale cache skill must not leak: {names:?}"
    );
    assert!(
        names.contains(&"dbtalk:dbtalk".to_string()),
        "got {names:?}"
    );
    assert!(
        !names.contains(&"dbtalk:legacy-db".to_string()),
        "got {names:?}"
    );
    assert!(
        names.contains(&"helper:gh-skill".to_string()),
        "got {names:?}"
    );
    assert!(
        names.contains(&"escape:safe-fallback".to_string()),
        "got {names:?}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn create_session_for_antigravity_and_grok_uses_session_new_and_wires_runtime() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let state_path = dir.path().join("mgr_acp_state.json");
    let lock_path = dir.path().join("mgr_acp_state.lock");
    fs::write(&state_path, r#"{"sessions":{}}"#).unwrap();

    let stub_script = dir.path().join("strict-acp-cli");
    let body = format!(
        r#"#!/usr/bin/env python3
import fcntl, json, sys, uuid
from pathlib import Path

STATE_FILE = Path({state:?})
LOCK_FILE = Path({lock:?})
is_grok = "agent" in sys.argv
thought_key = "reasoning_effort" if is_grok else "thought_level"
default_model = "grok-3-mini" if is_grok else "gemini-4-carbon"

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

def update_state(fn):
    with LOCK_FILE.open("a+", encoding="utf-8") as lf:
        fcntl.flock(lf.fileno(), fcntl.LOCK_EX)
        try:
            doc = json.loads(STATE_FILE.read_text(encoding="utf-8"))
            res = fn(doc)
            STATE_FILE.write_text(json.dumps(doc), encoding="utf-8")
            return res
        finally:
            fcntl.flock(lf.fileno(), fcntl.LOCK_UN)

def make_opts(rec):
    models = (
        [{{"value": "grok-3-mini"}}, {{"value": "grok-4"}}]
        if is_grok
        else [{{"value": "gemini-4-carbon"}}, {{"value": "gemini-4-neon"}}]
    )
    return [
        {{"id": "model", "currentValue": rec["model"], "options": models}},
        {{"id": thought_key, "currentValue": rec["effort"], "options": [{{"value": "low"}}, {{"value": "high"}}]}},
    ]

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialize":
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"protocolVersion": 1}}}})
    elif method == "session/new":
        def _new(doc):
            sid = str(uuid.uuid4())
            doc["sessions"][sid] = {{"model": default_model, "effort": "high"}}
            return sid
        sid = update_state(_new)
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": sid}}}})
    elif method == "session/resume":
        sid = str(params.get("sessionId") or "")
        rec = update_state(lambda doc: dict(doc["sessions"][sid]) if sid in doc["sessions"] else None)
        if rec is None:
            send({{"jsonrpc": "2.0", "id": req_id, "error": {{"code": -32000, "message": f"Failed to read session {{sid}}; retry, or load it with session/load"}}}})
        else:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{"configOptions": make_opts(rec)}}}})
    elif method == "session/set_config_option":
        sid = str(params.get("sessionId") or "")
        cid = params.get("configId")
        val = params.get("value")
        def _set(doc):
            rec = doc["sessions"][sid]
            if cid == "model":
                rec["model"] = val
            elif cid == thought_key:
                rec["effort"] = val
            return dict(rec)
        rec = update_state(_set)
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"configOptions": make_opts(rec)}}}})
    elif method == "session/prompt":
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
    else:
        if req_id is not None:
            send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
"#,
        state = state_path.to_string_lossy(),
        lock = lock_path.to_string_lossy(),
    );
    fs::write(&stub_script, body).unwrap();
    let mut perms = fs::metadata(&stub_script).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&stub_script, perms).unwrap();

    let stub_path_str = stub_script.to_string_lossy().to_string();
    let prefs_fn: PreferencesSnapshotFn = Arc::new(move || {
        let mut prefs = StoredPreferences::default();
        let agents = conflua_domain::preferences::StoredAgentsPreferences {
            antigravity: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(stub_path_str.clone()),
                permission: Some("full-access".into()),
                ..Default::default()
            }),
            grok: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(stub_path_str.clone()),
                permission: Some("full-access".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        prefs.agents = Some(agents);
        prefs
    });

    let mgr = RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
        prefs_fn,
    );

    let agy = mgr
        .create_session(
            RuntimeKind::Antigravity,
            "/tmp",
            Some("gemini-4-neon"),
            Some("low"),
        )
        .await
        .unwrap();
    assert_eq!(agy.runtime, RuntimeKind::Antigravity);
    assert_eq!(agy.model.as_deref(), Some("gemini-4-neon"));
    assert_eq!(agy.reasoning_effort.as_deref(), Some("low"));
    assert_eq!(agy.cwd.as_deref(), Some("/tmp"));
    assert_eq!(mgr.runtime_for_session(&agy.id), RuntimeKind::Antigravity);
    assert_eq!(
        mgr.inspect_session_presence(RuntimeKind::Antigravity, &agy.id)
            .await
            .0,
        SessionStatus::Idle
    );

    let grok = mgr
        .create_session(RuntimeKind::Grok, "/tmp", Some("grok-4"), Some("low"))
        .await
        .unwrap();
    assert_eq!(grok.runtime, RuntimeKind::Grok);
    assert_eq!(grok.model.as_deref(), Some("grok-4"));
    assert_eq!(grok.reasoning_effort.as_deref(), Some("low"));
    assert_eq!(grok.cwd.as_deref(), Some("/tmp"));
    assert_eq!(mgr.runtime_for_session(&grok.id), RuntimeKind::Grok);
    assert_eq!(
        mgr.inspect_session_presence(RuntimeKind::Grok, &grok.id)
            .await
            .0,
        SessionStatus::Idle
    );

    mgr.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn manager_normalizes_acp_turn_under_single_turn_id_and_backfills_codex_via_prepare() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let agy_stub = dir.path().join("stub-agy-norm.py");
    fs::write(
        &agy_stub,
        r#"#!/usr/bin/env python3
import json, sys, time

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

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
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"sessionId": "acp-norm-1"}})
    elif method == "session/resume":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"configOptions": []}})
    elif method == "session/prompt":
        sid = params["sessionId"]
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "thinking..."}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call", "toolCallId": "tc-1", "title": "conflua.room_list", "kind": "mcp", "status": "in_progress", "rawInput": {"toolName": "room_list"}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "tool_call_update", "toolCallId": "tc-1", "status": "completed", "rawOutput": {"rooms": [{"name": "Conflua"}]}}}})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "just hi back"}}}})
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
    elif req_id is not None:
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
"#,
    )
    .unwrap();
    let mut perms = fs::metadata(&agy_stub).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&agy_stub, perms).unwrap();

    let codex_stub = dir.path().join("stub-codex-norm.py");
    fs::write(
        &codex_stub,
        r#"#!/usr/bin/env python3
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"serverInfo": {"name": "stub"}}})
    elif method == "initialized":
        continue
    elif method == "thread/read":
        tid = params["threadId"]
        send({"jsonrpc": "2.0", "id": req_id, "result": {"thread": {"id": tid, "modelProvider": "openai", "status": {"type": "idle"}}}})
    elif method == "thread/resume":
        tid = params["threadId"]
        send({"jsonrpc": "2.0", "id": req_id, "result": {"thread": {"id": tid, "modelProvider": "openai", "status": {"type": "idle"}}}})
    elif method == "thread/queue/add":
        cid = params.get("clientUserMessageId", "")
        send({"jsonrpc": "2.0", "id": req_id, "result": {"queuedSubmission": {"id": "qs-1", "clientUserMessageId": cid}}})
    elif method == "thread/turns/list":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"data": [
            {"id": "turn-hist-1", "status": "completed", "items": [
                {"type": "userMessage", "id": "u1", "content": [{"type": "text", "text": "hist prompt"}]},
                {"type": "agentMessage", "id": "a1", "text": "hist answer"}
            ]}
        ]}})
    elif req_id is not None:
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
"#,
    )
    .unwrap();
    let mut perms = fs::metadata(&codex_stub).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&codex_stub, perms).unwrap();

    let agy_path = agy_stub.to_string_lossy().to_string();
    let codex_path = codex_stub.to_string_lossy().to_string();
    let prefs_fn: PreferencesSnapshotFn = Arc::new(move || StoredPreferences {
        agents: Some(conflua_domain::preferences::StoredAgentsPreferences {
            antigravity: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(agy_path.clone()),
                permission: Some("full-access".into()),
                ..Default::default()
            }),
            codex: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(codex_path.clone()),
                permission: Some("full-access".into()),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    });

    let mgr = RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
        prefs_fn,
    );

    // 1. ACP turn: single turn_id across prompt/reasoning/tool/assistant/finished, zero "session/update"
    let agy = mgr
        .create_session(RuntimeKind::Antigravity, "/tmp", None, None)
        .await
        .unwrap();
    let req = DeliveryRequest {
        delivery_id: "del-acp-1".into(),
        channel_id: "ch-1".into(),
        sender_channel_id: None,
        message_seq: 1,
        sender: "user".into(),
        recipient: "agy".into(),
        target_session_id: agy.id.clone(),
        client_message_id: "cm-acp-1".into(),
        workspace_path: "/tmp".into(),
        content: "just hi".into(),
        refer_message_seq: None,
        capabilities: Vec::new(),
        images: Vec::new(),
        steer_if_active: false,
        preferred_reasoning_effort: None,
        prompt_mode: crate::traits::PromptMode::Collaboration,
        direct_context_header: None,
    };
    mgr.deliver(&req).await.unwrap();

    let mut agy_events = Vec::new();
    for _ in 0..40 {
        let sub = mgr.terminal_hub().subscribe_events(&agy.id).unwrap();
        agy_events = sub.initial_events.clone();
        if agy_events.iter().any(|e| {
            matches!(
                e,
                crate::terminal::TerminalActivityEvent::TurnFinished { .. }
            )
        }) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        agy_events.iter().any(|e| matches!(
            e,
            crate::terminal::TerminalActivityEvent::ReasoningDelta { .. }
        )),
        "expected reasoning delta in {agy_events:?}"
    );
    assert!(
        agy_events.iter().any(|e| matches!(
            e,
            crate::terminal::TerminalActivityEvent::ReasoningCompleted { .. }
        )),
        "expected closed reasoning stream in {agy_events:?}"
    );
    assert!(
        agy_events.iter().any(|e| matches!(
            e,
            crate::terminal::TerminalActivityEvent::AssistantCompleted { .. }
        )),
        "expected closed assistant stream in {agy_events:?}"
    );
    assert!(
        agy_events.iter().any(|e| matches!(
            e,
            crate::terminal::TerminalActivityEvent::TurnFinished {
                status: crate::terminal::TerminalTurnStatus::Completed,
                ..
            }
        )),
        "expected completed TurnFinished in {agy_events:?}"
    );
    let turn_ids: std::collections::HashSet<&str> = agy_events
        .iter()
        .filter_map(|e| match e {
            crate::terminal::TerminalActivityEvent::TurnStarted { turn_id, .. }
            | crate::terminal::TerminalActivityEvent::TurnFinished { turn_id, .. }
            | crate::terminal::TerminalActivityEvent::ReasoningDelta { turn_id, .. }
            | crate::terminal::TerminalActivityEvent::ReasoningCompleted { turn_id, .. }
            | crate::terminal::TerminalActivityEvent::AssistantDelta { turn_id, .. }
            | crate::terminal::TerminalActivityEvent::AssistantCompleted { turn_id, .. }
            | crate::terminal::TerminalActivityEvent::StepStarted { turn_id, .. }
            | crate::terminal::TerminalActivityEvent::StepFinished { turn_id, .. } => {
                Some(turn_id.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        turn_ids.len(),
        1,
        "all ACP events must share one turn_id: {turn_ids:?}"
    );
    assert!(!turn_ids.contains("session/update"));

    // 2. Codex deliver does NOT fabricate synthetic TurnStarted/TurnFinished; prepare_terminal backfills history.
    mgr.remember_session_runtime("codex-th-1", RuntimeKind::Codex);
    let codex_req = DeliveryRequest {
        delivery_id: "del-codex-1".into(),
        channel_id: "ch-1".into(),
        sender_channel_id: None,
        message_seq: 2,
        sender: "user".into(),
        recipient: "codex".into(),
        target_session_id: "codex-th-1".into(),
        client_message_id: "cm-codex-1".into(),
        workspace_path: "/tmp".into(),
        content: "hello codex".into(),
        refer_message_seq: None,
        capabilities: Vec::new(),
        images: Vec::new(),
        steer_if_active: false,
        preferred_reasoning_effort: None,
        prompt_mode: crate::traits::PromptMode::Collaboration,
        direct_context_header: None,
    };
    mgr.deliver(&codex_req).await.unwrap();
    let before_prepare = mgr
        .terminal_hub()
        .subscribe_events("codex-th-1")
        .unwrap()
        .initial_events
        .clone();
    assert!(
        before_prepare.is_empty(),
        "Codex deliver must not fabricate synthetic turn events: {before_prepare:?}"
    );

    mgr.prepare_terminal(RuntimeKind::Codex, "codex-th-1")
        .await
        .unwrap();
    let after_prepare = mgr
        .terminal_hub()
        .subscribe_events("codex-th-1")
        .unwrap()
        .initial_events
        .clone();
    assert!(
        after_prepare.iter().any(|e| matches!(
            e,
            crate::terminal::TerminalActivityEvent::TurnStarted { turn_id, .. }
            if turn_id == "turn-hist-1"
        )),
        "prepare_terminal must seed backfill history: {after_prepare:?}"
    );
    assert!(
        after_prepare.iter().any(|e| matches!(
            e,
            crate::terminal::TerminalActivityEvent::TurnFinished { turn_id, .. }
            if turn_id == "turn-hist-1"
        )),
        "backfilled completed turn must include TurnFinished: {after_prepare:?}"
    );

    mgr.shutdown().await;
}

#[test]
fn qualify_plugin_skills_produces_contract_compliant_skill_ids() {
    let dir = tempfile::tempdir().unwrap();
    let skill_dir = dir.path().join("skills").join("dbtalk");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: dbtalk\ndescription: SQL helper\n---\nbody",
    )
    .unwrap();

    let raw = discover_skills_in_dir(&dir.path().join("skills"), "user", "plugin", Some("dbtalk"));
    let qualified = qualify_plugin_skills(raw, "dbtalk");
    assert_eq!(qualified.len(), 1);
    assert_eq!(qualified[0].option.name, "dbtalk:dbtalk");
    assert!(qualified[0].option.id.starts_with("skill-"));
    assert!(!qualified[0].option.id.contains(':'));
    assert!(crate::inline_skills::is_valid_capability_id(
        &qualified[0].option.id
    ));
}

#[tokio::test]
async fn apply_codex_proxy_and_find_session_propagate_errors_instead_of_swallowing() {
    let dir = tempfile::tempdir().unwrap();
    let missing_bin = dir
        .path()
        .join("nonexistent-codex-binary-for-error-propagation")
        .to_string_lossy()
        .to_string();
    let prefs_fn: PreferencesSnapshotFn = Arc::new(move || StoredPreferences {
        agents: Some(conflua_domain::preferences::StoredAgentsPreferences {
            codex: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(missing_bin.clone()),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    });
    let mgr = RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
        prefs_fn,
    );

    // A5-P0-2: apply_codex_proxy must NOT swallow rebuild/verify failures.
    let proxy_err = mgr.apply_codex_proxy().await.unwrap_err();
    assert!(
        !proxy_err.to_string().is_empty(),
        "expected non-empty error from apply_codex_proxy"
    );

    // P1-03: find_session with no runtime hint must propagate runtime failure when
    // no other runtime finds the session (instead of returning Ok(None) because Claude/ACP succeeded).
    let find_err = mgr
        .find_session("01960000-0000-7000-8000-000000000099", None)
        .await
        .unwrap_err();
    assert!(
        !find_err.to_string().is_empty(),
        "expected find_session to propagate primary runtime error"
    );

    // P1-05: rename_session on a known non-Codex runtime must fail with Configuration error.
    mgr.remember_session_runtime(
        "01960000-0000-7000-8000-000000000088",
        RuntimeKind::Antigravity,
    );
    let rename_err = mgr
        .rename_session("01960000-0000-7000-8000-000000000088", "new name")
        .await
        .unwrap_err();
    assert!(
        matches!(rename_err, RuntimeError::Configuration { .. }),
        "expected Configuration error for non-Codex rename, got {rename_err:?}"
    );

    mgr.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn codex_queue_delete_live_skills_merge_and_mcp_cursor_loop_guard() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let codex_stub = dir.path().join("stub-codex-hooks.py");
    fs::write(
        &codex_stub,
        r#"#!/usr/bin/env python3
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {}
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"serverInfo": {"name": "stub"}}})
    elif method == "initialized":
        continue
    elif method == "thread/queue/delete":
        sub_id = params.get("queuedSubmissionId")
        send({"jsonrpc": "2.0", "id": req_id, "result": {"deleted": sub_id == "qs-ok"}})
    elif method == "skills/list":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"data": [{
            "cwd": params.get("cwds", [""])[0],
            "skills": [{
                "name": "live-skill",
                "description": "from live codex rpc",
                "scope": "repo",
                "enabled": True,
                "path": "/tmp/live-skill/SKILL.md"
            }]
        }]}})
    elif method == "mcpServerStatus/list":
        # Deliberately return a repeating cursor with distinct servers to verify cursor-loop guard
        idx = 2 if params.get("cursor") else 1
        send({"jsonrpc": "2.0", "id": req_id, "result": {
            "data": [{"name": f"srv-{idx}", "authStatus": "authenticated"}],
            "nextCursor": "loop-cursor"
        }})
    elif method == "thread/loaded/list":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"data": ["01960000-0000-7000-8000-000000000011"]}})
    elif method == "thread/start":
        send({"jsonrpc": "2.0", "id": req_id, "result": {
            "thread": {
                "id": "01960000-0000-7000-8000-000000000099",
                "name": "Managed Codex",
                "modelProvider": "openai",
                "cwd": params.get("cwd", "/tmp"),
                "status": {"type": "idle"}
            }
        }})
    elif method == "thread/archive":
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
    elif method == "thread/list":
        data = [{"id": "01960000-0000-7000-8000-000000000099", "archived": True}] if params.get("archived") else []
        send({"jsonrpc": "2.0", "id": req_id, "result": {"data": data, "nextCursor": None}})
    elif req_id is not None:
        send({"jsonrpc": "2.0", "id": req_id, "result": {}})
"#,
    )
    .unwrap();
    let mut perms = fs::metadata(&codex_stub).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&codex_stub, perms).unwrap();

    let codex_path = codex_stub.to_string_lossy().to_string();
    let prefs_fn: PreferencesSnapshotFn = Arc::new(move || StoredPreferences {
        agents: Some(conflua_domain::preferences::StoredAgentsPreferences {
            codex: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(codex_path.clone()),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    });
    let mgr = RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
        prefs_fn,
    );

    // A4-P1-6: delete_codex_queued_submission
    assert!(mgr
        .codex_delete_queued_submission("01960000-0000-7000-8000-000000000011", "qs-ok")
        .await
        .unwrap());
    assert!(!mgr
        .codex_delete_queued_submission("01960000-0000-7000-8000-000000000011", "qs-miss")
        .await
        .unwrap());

    // A1-P1-8: live Codex skills/list merges cleanly
    let ws = dir.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    let skills = mgr
        .list_channel_skills_for_runtimes_async(&ws.to_string_lossy(), &[RuntimeKind::Codex], true)
        .await;
    assert!(
        skills.iter().any(|s| s.name == "live-skill"),
        "expected live-skill from Codex RPC in {skills:?}"
    );

    // P2-08: MCP server pagination must break cleanly when cursor repeats
    let mcp_err = mgr
        .list_mcp_servers("01960000-0000-7000-8000-000000000011")
        .await
        .unwrap_err();
    assert!(
        mcp_err.to_string().contains("cursor") || mcp_err.to_string().contains("分页"),
        "expected cursor loop error, got {mcp_err:?}"
    );

    // A1-P0-3: connected_sessions reports loaded Codex threads
    let sid = "01960000-0000-7000-8000-000000000011".to_string();
    let connected = mgr
        .connected_sessions(std::slice::from_ref(&sid))
        .await
        .unwrap();
    assert!(
        connected.contains(&sid),
        "expected loaded Codex thread in connected_sessions: {connected:?}"
    );

    // External collision guard regression: managed Codex threads created/subscribed via
    // Conflua must appear in active_managed_session_ids() and clear on close_session().
    let created = mgr
        .create_session(RuntimeKind::Codex, &ws.to_string_lossy(), None, None)
        .await
        .unwrap();
    assert!(
        mgr.active_managed_session_ids()
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&created.id)),
        "expected managed Codex session {} in active_managed_session_ids()",
        created.id
    );
    mgr.close_session(&created.id).await.unwrap();
    assert!(
        !mgr.active_managed_session_ids()
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&created.id)),
        "closed Codex session {} must be removed from active_managed_session_ids()",
        created.id
    );

    mgr.shutdown().await;
}

#[tokio::test]
async fn channel_skills_async_caches_within_ttl_and_bypasses_on_force_reload() {
    let dir = tempdir().unwrap();
    let ws = dir.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    write_skill(&ws, ".agents/skills", "skill-alpha", "first");

    let prefs_fn: PreferencesSnapshotFn = Arc::new(StoredPreferences::default);
    let mgr = RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
        prefs_fn,
    );
    let ws_str = ws.to_string_lossy().to_string();

    let first = mgr
        .list_channel_skills_for_runtimes_async(&ws_str, &[], false)
        .await;
    assert!(first.iter().any(|s| s.name == "skill-alpha"));

    // Add a second skill on disk: cached call (force_reload=false) still serves TTL snapshot.
    write_skill(&ws, ".agents/skills", "skill-beta", "second");
    let cached = mgr
        .list_channel_skills_for_runtimes_async(&ws_str, &[], false)
        .await;
    assert!(
        !cached.iter().any(|s| s.name == "skill-beta"),
        "expected TTL cache hit before force_reload"
    );

    // force_reload=true bypasses cache and discovers the newly added skill.
    let reloaded = mgr
        .list_channel_skills_for_runtimes_async(&ws_str, &[], true)
        .await;
    assert!(
        reloaded.iter().any(|s| s.name == "skill-beta"),
        "expected force_reload=true to bypass skills TTL cache"
    );

    mgr.shutdown().await;
}

#[test]
fn resolve_cli_executable_handles_cli_self_windows_macos_dev_and_fallback() {
    let dir = tempdir().unwrap();

    // 1. Direct conflua-cli executable keeps itself verbatim.
    let cli_unix = dir.path().join("bin").join("conflua-cli");
    assert_eq!(
        resolve_cli_executable(Some(&cli_unix)),
        cli_unix.display().to_string()
    );
    let cli_win = dir.path().join("bin").join("conflua-cli.exe");
    assert_eq!(
        resolve_cli_executable(Some(&cli_win)),
        cli_win.display().to_string()
    );

    // 2. Windows packaged layout & Cargo dev target/ dir resolve sibling conflua-cli[.exe].
    let win_dir = dir.path().join("install-win");
    fs::create_dir_all(&win_dir).unwrap();
    let win_gui = win_dir.join("conflua.exe");
    let win_cli = win_dir.join("conflua-cli.exe");
    fs::write(&win_gui, b"gui").unwrap();
    fs::write(&win_cli, b"cli").unwrap();
    assert_eq!(
        resolve_cli_executable(Some(&win_gui)),
        win_cli.display().to_string()
    );

    let dev_dir = dir.path().join("target").join("debug");
    fs::create_dir_all(&dev_dir).unwrap();
    let dev_gui = dev_dir.join("conflua");
    let dev_cli = dev_dir.join("conflua-cli");
    fs::write(&dev_gui, b"gui").unwrap();
    fs::write(&dev_cli, b"cli").unwrap();
    assert_eq!(
        resolve_cli_executable(Some(&dev_gui)),
        dev_cli.display().to_string()
    );

    // 3. macOS single-process .app resolves Contents/Resources/backend/conflua-cli.
    let app_contents = dir.path().join("Conflua.app").join("Contents");
    let mac_macos = app_contents.join("MacOS");
    let mac_backend = app_contents.join("Resources").join("backend");
    fs::create_dir_all(&mac_macos).unwrap();
    fs::create_dir_all(&mac_backend).unwrap();
    let mac_gui = mac_macos.join("conflua");
    let mac_cli = mac_backend.join("conflua-cli");
    fs::write(&mac_gui, b"gui").unwrap();
    fs::write(&mac_cli, b"cli").unwrap();
    assert_eq!(
        resolve_cli_executable(Some(&mac_gui)),
        mac_cli.display().to_string()
    );

    // 4. Missing sibling CLI falls back to "conflua" (never returns GUI or conflua-server).
    let isolated = dir.path().join("isolated");
    fs::create_dir_all(&isolated).unwrap();
    let solo_gui = isolated.join("conflua");
    let solo_server = isolated.join("conflua-server");
    fs::write(&solo_gui, b"gui").unwrap();
    fs::write(&solo_server, b"srv").unwrap();
    assert_eq!(resolve_cli_executable(Some(&solo_gui)), "conflua");
    assert_eq!(resolve_cli_executable(Some(&solo_server)), "conflua");
    assert_eq!(resolve_cli_executable(None), "conflua");

    let cfg = RuntimeManagerConfig::new_with_exe(
        "http://127.0.0.1:9081",
        dir.path().to_path_buf(),
        Some(&mac_gui),
    );
    assert_eq!(cfg.cli_executable, mac_cli.display().to_string());
}

#[tokio::test]
async fn remember_prompt_mode_syncs_to_lazy_and_cached_adapters_across_offline_model_switch() {
    use crate::traits::PromptMode;
    #[cfg(unix)]
    use crate::traits::CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND;

    let dir = tempdir().unwrap();
    let capture_path = dir.path().join("agy_resume_capture.jsonl");
    let capture_escaped = capture_path.display().to_string();
    let agy_stub = dir.path().join("stub_agy_mode.py");
    fs::write(
        &agy_stub,
        format!(
            r#"import json, sys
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
    elif method == "session/resume":
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps(params) + "\n")
        resp = {{
            "models": {{
                "currentModelId": "model-a",
                "availableModels": [
                    {{"modelId": "model-a", "name": "Model A"}},
                    {{"modelId": "model-b", "name": "Model B"}},
                ]
            }}
        }}
    elif method == "session/set_model":
        resp = {{}}
    else:
        resp = {{}}
    if rid is not None:
        sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": rid, "result": resp}}) + "\n")
        sys.stdout.flush()
"#
        ),
    )
    .unwrap();
    let launcher = dir.path().join("agy-wrapper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let python_bin = which_python();
        fs::write(
            &launcher,
            format!(
                "#!/bin/sh\nexec {python_bin} {} \"$@\"\n",
                agy_stub.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let prefs = conflua_domain::preferences::StoredPreferences {
        agents: Some(conflua_domain::preferences::StoredAgentsPreferences {
            antigravity: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(launcher.display().to_string()),
                permission: Some("full-access".into()),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mgr = RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
        Arc::new(move || prefs.clone()),
    );

    // 1. Simulate restart: adapters cache is empty when Direct mode is restored.
    let sid_before_init = "0194f1c1-aaaa-7000-8000-000000000001";
    mgr.remember_session_runtime(sid_before_init, RuntimeKind::Antigravity);
    mgr.remember_session_prompt_mode(sid_before_init, PromptMode::Direct);

    // Triggering offline update_session_model must lazily build adapters with Direct synced
    // and launch the ACP worker with CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND (not Collaboration).
    #[cfg(unix)]
    {
        let updated = mgr
            .update_session_model(sid_before_init, Some("model-b"), None)
            .await
            .expect("offline model update succeeds");
        assert_eq!(updated.model.as_deref(), Some("model-b"));

        let captured: serde_json::Value = serde_json::from_str(
            fs::read_to_string(&capture_path)
                .unwrap()
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            captured["_meta"]["antigravity"]["systemPrompt"]["append"],
            CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND
        );
        assert_eq!(captured["mcpServers"][0]["name"], "conflua");
    }

    // 2. All 4 lazily initialized child adapters must hold Direct for sid_before_init.
    let cached = mgr.snapshot_adapters();
    assert_eq!(
        cached.codex.prompt_mode_for_session(sid_before_init),
        PromptMode::Direct
    );
    assert_eq!(
        cached.agy.prompt_mode_for_session(sid_before_init),
        PromptMode::Direct
    );
    assert_eq!(
        cached.grok.prompt_mode_for_session(sid_before_init),
        PromptMode::Direct
    );
    assert_eq!(
        cached.claude.prompt_mode_for_session(sid_before_init),
        PromptMode::Direct
    );

    // 3. After adapters are already cached, remember_session_prompt_mode must sync immediately.
    let sid_after_init = "0194f1c1-bbbb-7000-8000-000000000002";
    mgr.remember_session_prompt_mode(sid_after_init, PromptMode::Direct);
    assert_eq!(
        cached.codex.prompt_mode_for_session(sid_after_init),
        PromptMode::Direct
    );
    assert_eq!(
        cached.agy.prompt_mode_for_session(sid_after_init),
        PromptMode::Direct
    );
    assert_eq!(
        cached.grok.prompt_mode_for_session(sid_after_init),
        PromptMode::Direct
    );
    assert_eq!(
        cached.claude.prompt_mode_for_session(sid_after_init),
        PromptMode::Direct
    );

    mgr.shutdown().await;
}

#[cfg(unix)]
fn which_python() -> &'static str {
    "python3"
}

#[tokio::test]
async fn close_session_on_removal_claude_skips_disk_scan_and_preserves_explicit_close() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let dir = tempdir().unwrap();
    let claude_dir = dir.path().join("claude-home");
    let proj_dir = claude_dir.join("projects").join("demo");
    fs::create_dir_all(&proj_dir).unwrap();

    let sid_on_disk = "01960000-0000-7000-8000-0000000000c1";
    let sid_missing = "01960000-0000-7000-8000-0000000000c2";
    let sid_agy_offline = "01960000-0000-7000-8000-0000000000a1";

    let transcript = proj_dir.join(format!("{sid_on_disk}.jsonl"));
    fs::write(
        &transcript,
        serde_json::json!({
            "type": "user",
            "sessionId": sid_on_disk,
            "cwd": dir.path().to_string_lossy(),
            "message": { "role": "user", "content": "hello claude" }
        })
        .to_string()
            + "\n",
    )
    .unwrap();

    let missing_bin = dir
        .path()
        .join("nonexistent-bin-for-fast-removal")
        .to_string_lossy()
        .to_string();
    let prefs_fn: PreferencesSnapshotFn = Arc::new(move || StoredPreferences {
        agents: Some(conflua_domain::preferences::StoredAgentsPreferences {
            codex: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(missing_bin.clone()),
                ..Default::default()
            }),
            antigravity: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(missing_bin.clone()),
                ..Default::default()
            }),
            grok: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(missing_bin.clone()),
                ..Default::default()
            }),
            claude: Some(conflua_domain::preferences::AgentPreferences {
                path: Some(missing_bin.clone()),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    });

    let mgr = RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf()),
        prefs_fn,
    );
    let activity_hits = Arc::new(AtomicUsize::new(0));
    let hits_cb = Arc::clone(&activity_hits);
    mgr.set_activity_callback(Arc::new(move |_| {
        hits_cb.fetch_add(1, Ordering::SeqCst);
    }));

    // Seed cached adapters and replace Claude adapter with one pointing at our temp config dir.
    let _ = mgr.snapshot_adapters();
    {
        let mut guard = mgr.adapters.lock().unwrap();
        let cached = guard.as_mut().unwrap();
        let claude = Arc::new(crate::claude::ClaudeRuntimeAdapter::new(
            "http://127.0.0.1:9081",
            crate::claude::ClaudeRuntimeConfig::default(),
            Some(claude_dir),
        ));
        claude.set_activity_callback(Some(mgr.forwarding_activity_callback()));
        cached.claude = claude;
    }

    mgr.remember_session_runtime(sid_on_disk, RuntimeKind::Claude);
    mgr.remember_session_runtime(sid_missing, RuntimeKind::Claude);
    mgr.remember_session_runtime(sid_agy_offline, RuntimeKind::Antigravity);

    // 1. Offline missing Claude session: fast removal returns Ok(()) without scanning/notifying.
    mgr.close_session_on_removal(sid_missing).await.unwrap();
    assert_eq!(activity_hits.load(Ordering::SeqCst), 0);

    // Explicit close_session still scans and reports SessionUnavailable.
    let err = mgr.close_session(sid_missing).await.unwrap_err();
    assert!(matches!(err, RuntimeError::SessionUnavailable { .. }));
    assert_eq!(activity_hits.load(Ordering::SeqCst), 0);

    // 2. Offline on-disk Claude session: fast removal returns Ok(()) without find_session/notify.
    mgr.close_session_on_removal(sid_on_disk).await.unwrap();
    assert_eq!(activity_hits.load(Ordering::SeqCst), 0);

    // Explicit close_session scans disk, finds transcript, returns Ok(()), and notifies once.
    mgr.close_session(sid_on_disk).await.unwrap();
    assert_eq!(activity_hits.load(Ordering::SeqCst), 1);

    // 3. Offline Antigravity session with nonexistent binary: fast removal succeeds without spawning.
    mgr.close_session_on_removal(sid_agy_offline).await.unwrap();

    mgr.shutdown().await;
}
