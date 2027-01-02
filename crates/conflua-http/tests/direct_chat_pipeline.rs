use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    Channel, ChannelStatus, Member, MemberKind, Presence, Room, RoomKind, WorkspaceKind,
};
use conflua_http::ports::{BoxFuture, RuntimeAdapterPort};
use conflua_http::state::AppConfig;
use conflua_http::{build_app, AppState};
use conflua_runtimes::terminal::{
    TerminalActivityEvent, TerminalHub, TerminalStepKind, TerminalStepStatus, TerminalTurnStatus,
};
use conflua_runtimes::traits::{DeliveryRequest, PromptMode};
use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
use futures_util::StreamExt;
use serde_json::{json, Value};
use tempfile::tempdir;
use tower::ServiceExt;

struct CreatedDirectRecord {
    cwd: String,
}

#[derive(Default)]
struct MockRuntimeState {
    created_direct: Vec<CreatedDirectRecord>,
    model_updates: Vec<(String, Option<String>, Option<String>)>,
    resumed_direct: Vec<String>,
    closed: Vec<String>,
    interrupted: Vec<String>,
    delivered: Vec<DeliveryRequest>,
    connected: HashSet<String>,
    fail_resume: bool,
    fail_close: bool,
    fail_deliver_once: bool,
    fail_model_update: Option<DomainError>,
    next_id: u64,
}

#[derive(Clone)]
struct MockDirectRuntime {
    hub: TerminalHub,
    state: Arc<Mutex<MockRuntimeState>>,
}

impl MockDirectRuntime {
    fn new() -> Self {
        Self {
            hub: TerminalHub::default(),
            state: Arc::new(Mutex::new(MockRuntimeState::default())),
        }
    }
}

impl RuntimeAdapterPort for MockDirectRuntime {
    fn list_models<'a>(
        &'a self,
        _runtime: &'a str,
        _session_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "models": [] })) })
    }

    fn list_sessions<'a>(
        &'a self,
        _runtime: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!([])) })
    }

    fn connected_sessions<'a>(
        &'a self,
        session_ids: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, DomainError>> {
        let guard = self.state.lock().unwrap();
        let out = session_ids
            .iter()
            .filter(|id| guard.connected.contains(id.as_str()))
            .cloned()
            .collect();
        Box::pin(async move { Ok(out) })
    }

    fn create_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.create_direct_session(runtime, cwd, model, effort)
    }

    fn create_direct_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let mut guard = self.state.lock().unwrap();
        guard.next_id += 1;
        let sid = format!("direct-{runtime}-{}", guard.next_id);
        guard.connected.insert(sid.clone());
        guard.created_direct.push(CreatedDirectRecord {
            cwd: cwd.to_string(),
        });
        let model_out = model.map(ToOwned::to_owned);
        let effort_out = effort.map(ToOwned::to_owned);
        let rt_out = runtime.to_string();
        Box::pin(async move {
            Ok(json!({
                "id": sid,
                "runtime": rt_out,
                "model": model_out,
                "reasoningEffort": effort_out,
                "status": "active",
            }))
        })
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.resume_direct_session(session_id, _cwd, None)
    }

    fn resume_direct_session<'a>(
        &'a self,
        session_id: &'a str,
        _cwd: &'a str,
        _preferred_reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let mut guard = self.state.lock().unwrap();
        guard.resumed_direct.push(session_id.to_string());
        if guard.fail_resume {
            return Box::pin(async {
                Err(DomainError::unavailable(
                    "session_resume_failed",
                    "session unavailable",
                ))
            });
        }
        guard.connected.insert(session_id.to_string());
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "id": sid, "status": "active" })) })
    }

    fn deliver_direct<'a>(
        &'a self,
        request: DeliveryRequest,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let mut guard = self.state.lock().unwrap();
        if guard.fail_deliver_once {
            guard.fail_deliver_once = false;
            return Box::pin(async {
                Err(DomainError::unavailable(
                    "direct_delivery_failed",
                    "transient delivery failure",
                ))
            });
        }
        guard.delivered.push(request);
        Box::pin(async { Ok(json!({ "accepted": true })) })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let mut guard = self.state.lock().unwrap();
        guard.model_updates.push((
            session_id.to_string(),
            model.map(ToOwned::to_owned),
            reasoning_effort.map(ToOwned::to_owned),
        ));
        if let Some(err) = guard.fail_model_update.clone() {
            return Box::pin(async move { Err(err) });
        }
        let sid = session_id.to_string();
        let m = model.map(ToOwned::to_owned);
        let e = reasoning_effort.map(ToOwned::to_owned);
        Box::pin(async move {
            Ok(json!({
                "sessionId": sid,
                "currentModel": m,
                "currentReasoningEffort": e,
            }))
        })
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.state
            .lock()
            .unwrap()
            .interrupted
            .push(session_id.to_string());
        Box::pin(async { Ok(json!({ "status": "interrupted" })) })
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let mut guard = self.state.lock().unwrap();
        guard.closed.push(session_id.to_string());
        guard.connected.remove(session_id);
        if guard.fail_close {
            return Box::pin(async {
                Err(DomainError::unavailable("close_failed", "close failed"))
            });
        }
        Box::pin(async { Ok(json!({ "status": "closed" })) })
    }

    fn list_member_mcp<'a>(
        &'a self,
        _session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "servers": [] })) })
    }

    fn list_channel_skills<'a>(
        &'a self,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "skills": [] })) })
    }

    fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }

    fn terminal_hub(&self) -> Option<TerminalHub> {
        Some(self.hub.clone())
    }
}

async fn send_json(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    for (k, v) in headers {
        builder = builder.header(*k, *v);
    }
    let resp = app
        .clone()
        .oneshot(
            builder
                .body(match body {
                    Some(v) => Body::from(v.to_string()),
                    None => Body::empty(),
                })
                .unwrap(),
        )
        .await
        .unwrap();
    let st = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (st, val)
}

async fn setup_direct_app() -> (
    tempfile::TempDir,
    Storage,
    AppState,
    axum::Router,
    MockDirectRuntime,
    Room,
    Channel,
    Room,
    Channel,
) {
    let dir = tempdir().unwrap();
    let db = dir.path().join("direct-e2e.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let runtime = MockDirectRuntime::new();
    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(Arc::new(runtime.clone()));

    let chats_dir = dir.path().join("chats");
    let direct_room = storage
        .ensure_default_direct_room(&chats_dir)
        .await
        .unwrap();
    let direct_ch = storage
        .list_channels(&direct_room.id, Some("active"))
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap();

    // Also create a regular project room for zero-regression & anti-dup checks.
    let proj_ws = dir.path().join("proj");
    std::fs::create_dir_all(&proj_ws).unwrap();
    let proj_room = Room {
        id: "r_proj".into(),
        name: "Normal Project".into(),
        workspace_path: proj_ws.to_string_lossy().to_string(),
        raw_workspace_path: proj_ws.to_string_lossy().to_string(),
        description: String::new(),
        created_at: Some(Utc::now()),
        archived_at: None,
        repository_key: None,
        room_kind: RoomKind::Project,
    };
    storage.insert_room(&proj_room).await.unwrap();
    let proj_ch = Channel {
        id: "c_proj".into(),
        room_id: proj_room.id.clone(),
        name: "main".into(),
        description: String::new(),
        working_path: proj_room.workspace_path.clone(),
        is_default: true,
        status: ChannelStatus::Active,
        workspace_kind: WorkspaceKind::Existing,
        branch: None,
        base_branch: None,
        base_commit: None,
        created_at: Some(Utc::now()),
        archived_at: None,
    };
    storage.insert_channel(&proj_ch).await.unwrap();
    storage
        .insert_member(
            &proj_room.id,
            &proj_ch.id,
            &Member {
                id: "m_proj_human".into(),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "用户".into(),
                initials: "用户".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "user".into(),
                observed_at: None,
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    // Also add an agent member (with bound session) to the regular project room for zero-regression publish check.
    storage
        .upsert_session(
            &proj_room.id,
            &conflua_domain::models::Session {
                id: "sess-proj-agent".into(),
                name: "Worker".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: None,
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(Utc::now()),
                can_rename: false,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &proj_room.id,
            &proj_ch.id,
            &Member {
                id: "m_proj_agent".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-proj-agent".into()),
                group_id: None,
                name: "Worker".into(),
                initials: "W".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "codex".into(),
                observed_at: None,
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let app = build_app(state.clone());
    (
        dir,
        storage,
        state,
        app,
        runtime,
        direct_room,
        direct_ch,
        proj_room,
        proj_ch,
    )
}

#[tokio::test]
async fn direct_chat_lazy_create_stream_replay_persist_switch_interrupt_and_antidup() {
    let (_dir, storage, state, app, mock_rt, direct_room, direct_ch, _proj_room, proj_ch) =
        setup_direct_app().await;
    let dch = direct_ch.id.clone();

    // 1. Ordinary project rejects /direct/state with 409 direct_room_required.
    let (st, err) = send_json(
        &app,
        "GET",
        &format!("/api/channel/{}/direct/state", proj_ch.id),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "direct_room_required");

    // 2. Empty direct channel state has null binding fields and activeTurn = null.
    let (st, init_state) = send_json(
        &app,
        "GET",
        &format!("/api/channel/{dch}/direct/state"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(init_state["roomId"], direct_room.id);
    assert_eq!(init_state["channelId"], dch);
    assert!(init_state["runtime"].is_null());
    assert!(init_state["sessionId"].is_null());
    assert!(init_state["activeTurn"].is_null());

    // Subscribe to direct wire events before sending message (simulating SSE/WS client).
    let mut wire_rx = state.direct_streams.subscribe();

    // 3. First message lazily creates direct session (no @, no pre-added member) + passes contextRef.
    let (st, send1) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "d-pub-1",
            "content": "Inspect current project",
            "runtime": "codex",
            "model": "gpt-5.4",
            "reasoningEffort": "high",
            "contextRef": {
                "roomId": "r_proj",
                "roomName": "Normal Project",
                "channelId": "c_proj",
                "channelName": "main"
            }
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "resp={send1}");
    assert!(send1["noticeMessage"].is_null());
    let sid1 = send1["state"]["sessionId"].as_str().unwrap().to_string();
    assert_eq!(send1["state"]["runtime"], "codex");
    assert_eq!(send1["state"]["model"], "gpt-5.4");
    assert!(send1["activeTurn"].is_object());
    let turn1_id = send1["activeTurn"]["turnId"]
        .as_str()
        .expect("activeTurn.turnId should be populated immediately")
        .to_string();
    assert!(!turn1_id.is_empty());
    assert_ne!(turn1_id, "turn-1");

    {
        let g = mock_rt.state.lock().unwrap();
        assert_eq!(g.created_direct.len(), 1);
        assert_eq!(g.created_direct[0].cwd, direct_room.workspace_path);
        assert_eq!(g.delivered.len(), 1);
        assert_eq!(g.delivered[0].prompt_mode, PromptMode::Direct);
        assert_eq!(g.delivered[0].workspace_path, direct_room.workspace_path);
        let ctx_hdr = g.delivered[0].direct_context_header.as_deref().unwrap();
        assert!(ctx_hdr.contains("Normal Project"));
        assert!(ctx_hdr.contains("r_proj"));
        assert!(ctx_hdr.contains("c_proj"));
    }

    // 4. Concurrent send while turn is streaming returns 409 direct_turn_in_progress.
    let (st, busy_err) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "content": "Second overlapping message",
            "runtime": "codex",
            "model": "gpt-5.4"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(busy_err["code"], "direct_turn_in_progress");

    // 5. Push streaming events through TerminalHub (step + multi-segment assistant text).
    mock_rt.hub.append_event(
        &sid1,
        TerminalActivityEvent::TurnStarted {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-1".into(),
            prompt: Some("Inspect current project".into()),
            has_images: Some(false),
        },
    );
    mock_rt.hub.append_event(
        &sid1,
        TerminalActivityEvent::StepStarted {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-1".into(),
            item_id: "step-1".into(),
            kind: TerminalStepKind::Mcp,
            title: "conflua.task_list".into(),
            server: Some("conflua".into()),
            tool: Some("task_list".into()),
            input: None,
            conflua_summary: None,
        },
    );
    mock_rt.hub.append_event(
        &sid1,
        TerminalActivityEvent::AssistantDelta {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-1".into(),
            item_id: "msg-seg-1".into(),
            delta: "Hello ".into(),
        },
    );
    mock_rt.hub.append_event(
        &sid1,
        TerminalActivityEvent::AssistantDelta {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-1".into(),
            item_id: "msg-seg-1".into(),
            delta: "World!".into(),
        },
    );

    // Wait for wire delta and verify reconnect replay via GET /direct/state.
    let mut saw_delta = false;
    let mut saw_step = false;
    for _ in 0..20 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_step" {
                saw_step = true;
            }
            if ev.event_type == "direct_stream_delta" && ev.payload["content"] == "Hello World!" {
                saw_delta = true;
                break;
            }
        }
    }
    assert!(saw_step, "expected direct_stream_step");
    assert!(saw_delta, "expected direct_stream_delta");

    let (st, mid_state) = send_json(
        &app,
        "GET",
        &format!("/api/channel/{dch}/direct/state"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(mid_state["activeTurn"]["content"], "Hello World!");

    // 6. Anti-duplicate guard: direct-room message_publish with X-Conflua-Session-Id is rejected.
    let (st, dup_err) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/message"),
        Some(json!({
            "publicationId": "accidental-pub-1",
            "content": "Should be blocked",
            "mentionedMemberIds": [send1["message"]["senderId"]]
        })),
        &[("X-Conflua-Session-Id", &sid1)],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(dup_err["code"], "direct_channel_publish_not_needed");

    // Finish turn-1 -> auto-persisted as standard Message with directMeta.
    mock_rt.hub.append_event(
        &sid1,
        TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-1".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(42),
        },
    );
    let mut finished_msg_id = None;
    for _ in 0..20 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(300), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_finished" {
                assert_eq!(ev.payload["status"], "completed");
                finished_msg_id = ev.payload["messageId"].as_str().map(ToOwned::to_owned);
                break;
            }
        }
    }
    let finished_msg_id = finished_msg_id.expect("expected persisted messageId on finish");
    let saved_reply = storage
        .find_message(&direct_room.id, &dch, &finished_msg_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved_reply.content, "Hello World!");
    assert_eq!(
        saved_reply.direct_meta.as_ref().unwrap().turn_id.as_deref(),
        Some(turn1_id.as_str())
    );
    assert_eq!(
        saved_reply.publication_id.as_deref(),
        Some(format!("direct-turn-{turn1_id}").as_str())
    );
    assert_eq!(
        saved_reply
            .direct_meta
            .as_ref()
            .unwrap()
            .turn_status
            .as_deref(),
        Some("completed")
    );
    assert_eq!(
        saved_reply.direct_meta.as_ref().unwrap().duration_ms,
        Some(42)
    );
    assert_eq!(saved_reply.direct_meta.as_ref().unwrap().steps.len(), 1);
    assert_eq!(
        saved_reply.direct_meta.as_ref().unwrap().steps[0].item_id,
        "step-1"
    );
    let (st, fetched_direct_msg) = send_json(
        &app,
        "GET",
        &format!("/api/channel/{dch}/message/{finished_msg_id}"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(fetched_direct_msg["directMeta"]["durationMs"], 42);
    assert_eq!(
        fetched_direct_msg["directMeta"]["steps"][0]["itemId"],
        "step-1"
    );
    assert_eq!(
        fetched_direct_msg["directMeta"]["steps"][0]["title"],
        "conflua.task_list"
    );

    // 7. Same-agent model change reuses exact same sessionId and calls update_session_model.
    let (st, sel_resp) = send_json(
        &app,
        "PATCH",
        &format!("/api/channel/{dch}/direct/selection"),
        Some(json!({
            "runtime": "codex",
            "model": "gpt-5.4-mini",
            "reasoningEffort": "medium"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(sel_resp["sessionId"], sid1);
    assert_eq!(sel_resp["model"], "gpt-5.4-mini");
    assert_eq!(mock_rt.state.lock().unwrap().model_updates.len(), 1);

    // 8. Cross-agent seamless switch even when old session close fails:
    // creates new session, emits system_notice, preserves previous messages.
    mock_rt.state.lock().unwrap().fail_close = true;
    mock_rt.state.lock().unwrap().connected.remove(&sid1);
    let (st, sw_resp) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "d-pub-switch",
            "content": "Continue on Claude",
            "runtime": "claude",
            "model": "claude-sonnet-4",
            "reasoningEffort": "high"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "resp={sw_resp}");
    let sid2 = sw_resp["state"]["sessionId"].as_str().unwrap().to_string();
    assert_ne!(sid2, sid1);
    assert_eq!(sw_resp["state"]["runtime"], "claude");
    assert_eq!(sw_resp["noticeMessage"]["messageKind"], "system_notice");
    assert_eq!(
        sw_resp["noticeMessage"]["directMeta"]["noticeKind"],
        "agent_switched"
    );
    assert_eq!(
        sw_resp["noticeMessage"]["directMeta"]["previousRuntime"],
        "codex"
    );
    assert_eq!(
        sw_resp["noticeMessage"]["directMeta"]["previousModel"],
        "gpt-5.4-mini"
    );

    // 9. Interrupt mid-stream persists partial output with turnStatus = "cancelled".
    mock_rt.hub.append_event(
        &sid2,
        TerminalActivityEvent::AssistantDelta {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-2".into(),
            item_id: "seg-cancel".into(),
            delta: "Partial reply".into(),
        },
    );
    for _ in 0..20 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_delta" {
                break;
            }
        }
    }
    let (st, int_resp) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/interrupt"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(int_resp["status"], "interrupted");

    let mut cancelled_msg_id = None;
    for _ in 0..20 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(300), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_finished" && ev.payload["status"] == "cancelled" {
                cancelled_msg_id = ev.payload["messageId"].as_str().map(ToOwned::to_owned);
                break;
            }
        }
    }
    let cancelled_msg = storage
        .find_message(&direct_room.id, &dch, &cancelled_msg_id.unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cancelled_msg.content, "Partial reply");
    assert_eq!(
        cancelled_msg
            .direct_meta
            .as_ref()
            .unwrap()
            .turn_status
            .as_deref(),
        Some("cancelled")
    );

    // 10. Tool-only completed turn persists clear non-empty fallback text.
    let (st, _) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "d-pub-tool-only",
            "content": "Run a tool only",
            "runtime": "claude",
            "model": "claude-sonnet-4"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    mock_rt.hub.append_event(
        &sid2,
        TerminalActivityEvent::StepFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-3".into(),
            item_id: "step-tool".into(),
            kind: TerminalStepKind::Mcp,
            status: TerminalStepStatus::Completed,
            title: Some("conflua.room_list".into()),
            exit_code: None,
            duration_ms: Some(12),
            output: Some("ok".into()),
            error: None,
            files: Some(Vec::new()),
            truncated: Some(false),
            conflua_summary: None,
        },
    );
    mock_rt.hub.append_event(
        &sid2,
        TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-3".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(15),
        },
    );
    let mut tool_only_id = None;
    for _ in 0..20 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(300), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_finished" && ev.payload["status"] == "completed" {
                tool_only_id = ev.payload["messageId"].as_str().map(ToOwned::to_owned);
                break;
            }
        }
    }
    let tool_only_msg = storage
        .find_message(&direct_room.id, &dch, &tool_only_id.unwrap())
        .await
        .unwrap()
        .unwrap();
    assert!(!tool_only_msg.content.trim().is_empty());
    assert!(tool_only_msg.content.contains("1"));

    // 11. SSE endpoint replays initial direct_state event cleanly.
    let sse_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/channel/{dch}/direct/stream"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), StatusCode::OK);
    let mut body_stream = sse_resp.into_body().into_data_stream();
    let first_chunk = tokio::time::timeout(Duration::from_secs(2), body_stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let first_text = String::from_utf8_lossy(&first_chunk);
    assert!(first_text.contains("event: direct_state"));
    assert!(first_text.contains(&dch));

    // Verify all messages preserved (user1, reply1, notice, user2, cancelled_reply2, user3, tool_only_reply3).
    let all_msgs = storage
        .select_message_window(
            &direct_room.id,
            &dch,
            &conflua_storage::MessageFilter {
                limit: 50,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(all_msgs.len(), 7);

    // 12. Verify normal project room message_publish is completely unaffected.
    let (st, norm_pub) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{}/message", proj_ch.id),
        Some(json!({
            "publicationId": "proj-ok-1",
            "content": "normal room message",
            "mentionedMemberIds": ["m_proj_agent"]
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "resp={norm_pub}");

    // 13. Clearing a direct channel mid-turn invalidates the epoch and prevents stale write-back.
    let (st, _) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "d-pub-clear-mid-turn",
            "content": "Will be cleared",
            "runtime": "claude",
            "model": "claude-sonnet-4"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    mock_rt.hub.append_event(
        &sid2,
        TerminalActivityEvent::AssistantDelta {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-4".into(),
            item_id: "seg-stale".into(),
            delta: "Should never persist".into(),
        },
    );
    for _ in 0..20 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_delta" {
                break;
            }
        }
    }
    let (st, cleared) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/clear"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "clear={cleared}");
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(
        storage.count_messages(&direct_room.id, &dch).await.unwrap(),
        0
    );
    assert!(storage
        .get_direct_channel_state(&direct_room.id, &dch)
        .await
        .unwrap()
        .is_none());

    storage.pool().close().await;
}

#[tokio::test]
async fn direct_chat_security_selection_replay_and_delivery_retry_guards() {
    let (_dir, storage, state, app, mock_rt, direct_room, direct_ch, _proj_room, _proj_ch) =
        setup_direct_app().await;
    let dch = direct_ch.id.clone();

    // --- Fix #1: LFI removal, message_max_length, inline_skills, and managed image projection ---
    // Passing arbitrary local file path via `images` is rejected by deny_unknown_fields.
    let (st, lfi_err) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "content": "read this",
            "runtime": "codex",
            "images": [{ "path": "/etc/passwd", "mediaType": "image/png" }]
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(lfi_err["code"], "validation_error");

    // Overlong content is rejected with 422 message_too_long.
    let too_long = "a".repeat(state.config.message_max_length + 1);
    let (st, len_err) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({ "content": too_long, "runtime": "codex" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(len_err["code"], "message_too_long");

    // Undeclared inline skill is rejected with 422 validation_error.
    let (st, skill_err) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({ "content": "run [/check](skill:check)", "runtime": "codex" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(skill_err["code"], "validation_error");

    // Upload a real tiny 1x1 PNG into LocalImageStore for managed image projection test.
    let png_bytes: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let saved_img = state
        .images
        .for_channel(&dch)
        .unwrap()
        .save(&direct_room.id, png_bytes)
        .unwrap();
    let img_url = format!("/api/channel/{dch}/image/{}", saved_img.id);

    // --- Fix #3: Empty channel PATCH selection -> first POST message writes NO system_notice ---
    let (st, pre1) = send_json(
        &app,
        "PATCH",
        &format!("/api/channel/{dch}/direct/selection"),
        Some(json!({ "runtime": "codex", "model": "gpt-5.4" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pre1["runtime"], "codex");
    assert!(pre1["sessionId"].is_null());
    assert!(pre1.get("noticeMessage").is_none());

    let (st, pre2) = send_json(
        &app,
        "PATCH",
        &format!("/api/channel/{dch}/direct/selection"),
        Some(json!({ "runtime": "claude", "model": "claude-sonnet-4" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pre2["runtime"], "claude");
    assert!(pre2.get("noticeMessage").is_none());

    // First POST includes managed image + out-of-sandbox traversal image link.
    let first_content = format!("Look ![ok]({img_url}) and ![bad](../../etc/passwd.png)");
    let (st, first_resp) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "fix-pub-1",
            "content": first_content,
            "runtime": "codex",
            "model": "gpt-5.4"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "resp={first_resp}");
    assert!(first_resp["noticeMessage"].is_null());
    let sid1 = first_resp["state"]["sessionId"]
        .as_str()
        .unwrap()
        .to_string();
    {
        let g = mock_rt.state.lock().unwrap();
        assert_eq!(g.delivered.len(), 1);
        assert_eq!(g.delivered[0].images.len(), 1);
        assert!(g.delivered[0].images[0].path.contains(&saved_img.id));
    }

    // Streaming PATCH /selection is blocked with 409 direct_turn_in_progress.
    let (st, patch_busy) = send_json(
        &app,
        "PATCH",
        &format!("/api/channel/{dch}/direct/selection"),
        Some(json!({ "runtime": "claude", "model": "claude-sonnet-4" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(patch_busy["code"], "direct_turn_in_progress");

    // --- Fix #4: publication_id replay BEFORE side effects (even when runtime differs!) ---
    let (st, replay_resp) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "fix-pub-1",
            "content": first_content,
            "runtime": "claude",
            "model": "claude-sonnet-4"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "replay={replay_resp}");
    assert_eq!(replay_resp["message"]["id"], first_resp["message"]["id"]);
    assert!(replay_resp["noticeMessage"].is_null());
    assert_eq!(mock_rt.state.lock().unwrap().created_direct.len(), 1);
    assert!(mock_rt.state.lock().unwrap().closed.is_empty());

    // Finish active turn so we can test PATCH switch.
    mock_rt.hub.append_event(
        &sid1,
        TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "t-fix-1".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(10),
        },
    );
    for _ in 0..40 {
        if !state.direct_streams.is_turn_active(&dch) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    // Active codex session -> PATCH selection to claude closes old session, writes 1 notice,
    // clears session_id; next POST with claude creates session with 0 duplicate notice.
    let (st, sw_patch) = send_json(
        &app,
        "PATCH",
        &format!("/api/channel/{dch}/direct/selection"),
        Some(json!({ "runtime": "claude", "model": "claude-sonnet-4" })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "sw_patch={sw_patch}");
    assert!(sw_patch["sessionId"].is_null());
    assert_eq!(sw_patch["runtime"], "claude");
    assert_eq!(sw_patch["noticeMessage"]["messageKind"], "system_notice");
    assert_eq!(
        sw_patch["noticeMessage"]["directMeta"]["previousRuntime"],
        "codex"
    );
    for _ in 0..30 {
        if mock_rt.state.lock().unwrap().closed.contains(&sid1) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(mock_rt.state.lock().unwrap().closed.contains(&sid1));

    // --- Fix #4: deliver_direct failure skips `finishing` so immediate retry succeeds ---
    mock_rt.state.lock().unwrap().fail_deliver_once = true;
    let (st, fail_resp) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "fix-pub-fail",
            "content": "trigger transient error",
            "runtime": "claude",
            "model": "claude-sonnet-4"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "resp={fail_resp}");
    assert!(
        !state.direct_streams.is_turn_active(&dch),
        "empty failed turn must not stall in finishing"
    );

    let (st, retry_resp) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "fix-pub-retry",
            "content": "immediate retry",
            "runtime": "claude",
            "model": "claude-sonnet-4"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "retry={retry_resp}");
    assert!(
        retry_resp["noticeMessage"].is_null(),
        "must not emit duplicate system_notice after PATCH selection"
    );

    // Count total system_notice messages: must be strictly 1.
    let all_msgs = storage
        .select_message_window(
            &direct_room.id,
            &dch,
            &conflua_storage::MessageFilter {
                limit: 50,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let notice_count = all_msgs
        .iter()
        .filter(|m| m.message_kind == conflua_domain::models::MessageKind::SystemNotice)
        .count();
    assert_eq!(notice_count, 1);

    storage.pool().close().await;
}

#[tokio::test]
async fn direct_chat_same_agent_model_update_fallback_and_validation_guard() {
    let (_dir, storage, state, app, mock_rt, direct_room, direct_ch, _proj_room, _proj_ch) =
        setup_direct_app().await;
    let dch = direct_ch.id.clone();
    let mut wire_rx = state.direct_streams.subscribe();

    // Seed an active codex session and complete turn 1.
    let (st, send1) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "t36-pub-1",
            "content": "Initial message",
            "runtime": "codex",
            "model": "gpt-5.4",
            "reasoningEffort": "high"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "resp={send1}");
    let sid1 = send1["state"]["sessionId"].as_str().unwrap().to_string();
    mock_rt.hub.append_event(
        &sid1,
        TerminalActivityEvent::AssistantDelta {
            seq: 0,
            ts: String::new(),
            turn_id: "t36-turn-1".into(),
            item_id: "t36-seg-1".into(),
            delta: "First reply".into(),
        },
    );
    mock_rt.hub.append_event(
        &sid1,
        TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "t36-turn-1".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(10),
        },
    );
    let mut finished_1 = false;
    for _ in 0..30 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_finished" && ev.payload["status"] == "completed" {
                finished_1 = true;
                break;
            }
        }
    }
    assert!(finished_1, "expected turn 1 to finish");

    // Scenario 1: PATCH /direct/selection falls back on non-422 update_member_model failure (503).
    mock_rt.state.lock().unwrap().fail_model_update = Some(DomainError::unavailable(
        "session_model_unavailable",
        "stale session disconnected",
    ));
    let (st, patch_fb) = send_json(
        &app,
        "PATCH",
        &format!("/api/channel/{dch}/direct/selection"),
        Some(json!({
            "runtime": "codex",
            "model": "gpt-5.4-mini",
            "reasoningEffort": "medium"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "patch_fb={patch_fb}");
    assert_eq!(patch_fb["runtime"], "codex");
    assert_eq!(patch_fb["model"], "gpt-5.4-mini");
    assert_eq!(patch_fb["reasoningEffort"], "medium");
    assert!(patch_fb["sessionId"].is_null());
    assert!(patch_fb["memberId"].is_null());
    assert!(patch_fb["presence"].is_null());
    assert!(patch_fb.get("noticeMessage").is_none());

    // Old stale session is closed in the background.
    for _ in 0..30 {
        if mock_rt.state.lock().unwrap().closed.contains(&sid1) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(mock_rt.state.lock().unwrap().closed.contains(&sid1));
    assert_eq!(mock_rt.state.lock().unwrap().model_updates.len(), 1);
    assert_eq!(mock_rt.state.lock().unwrap().model_updates[0].0, sid1);

    // Subsequent POST /direct/message lazily creates a fresh session and streams reply with no system_notice.
    mock_rt.state.lock().unwrap().fail_model_update = None;
    let (st, send2) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "t36-pub-2",
            "content": "After PATCH fallback",
            "runtime": "codex",
            "model": "gpt-5.4-mini",
            "reasoningEffort": "medium"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "send2={send2}");
    assert!(send2["noticeMessage"].is_null());
    let sid2 = send2["state"]["sessionId"].as_str().unwrap().to_string();
    assert_ne!(sid2, sid1);
    assert_eq!(send2["state"]["model"], "gpt-5.4-mini");
    assert_eq!(mock_rt.state.lock().unwrap().created_direct.len(), 2);

    mock_rt.hub.append_event(
        &sid2,
        TerminalActivityEvent::AssistantDelta {
            seq: 0,
            ts: String::new(),
            turn_id: "t36-turn-2".into(),
            item_id: "t36-seg-2".into(),
            delta: "Rebuilt after PATCH".into(),
        },
    );
    mock_rt.hub.append_event(
        &sid2,
        TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "t36-turn-2".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(12),
        },
    );
    let mut reply2_id = None;
    for _ in 0..30 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_finished" && ev.payload["status"] == "completed" {
                reply2_id = ev.payload["messageId"].as_str().map(ToOwned::to_owned);
                break;
            }
        }
    }
    let reply2 = storage
        .find_message(&direct_room.id, &dch, &reply2_id.unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply2.content, "Rebuilt after PATCH");

    // 422 validation error on PATCH /direct/selection still rejects and keeps active session untouched.
    mock_rt.state.lock().unwrap().fail_model_update = Some(DomainError::invalid_input(
        "validation_error",
        "invalid model parameter",
    ));
    let (st, patch_422) = send_json(
        &app,
        "PATCH",
        &format!("/api/channel/{dch}/direct/selection"),
        Some(json!({
            "runtime": "codex",
            "model": "bad-model",
            "reasoningEffort": "medium"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "resp={patch_422}");
    assert_eq!(patch_422["code"], "validation_error");
    let (st, state_after_patch_422) = send_json(
        &app,
        "GET",
        &format!("/api/channel/{dch}/direct/state"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(state_after_patch_422["sessionId"], sid2);
    assert_eq!(state_after_patch_422["model"], "gpt-5.4-mini");
    assert!(!mock_rt.state.lock().unwrap().closed.contains(&sid2));

    // Scenario 2: POST /direct/message falls back on non-422 update_member_model failure (409 rejected),
    // immediately creates a replacement session, closes the stale session, delivers, and completes with no system_notice.
    mock_rt.state.lock().unwrap().fail_model_update = Some(DomainError::conflict(
        "session_model_update_rejected",
        "stale session rejected model switch",
    ));
    let (st, send3) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "t36-pub-3",
            "content": "Switch model on send",
            "runtime": "codex",
            "model": "gpt-5.5",
            "reasoningEffort": "high"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "send3={send3}");
    assert!(send3["noticeMessage"].is_null());
    let sid3 = send3["state"]["sessionId"].as_str().unwrap().to_string();
    assert_ne!(sid3, sid2);
    assert_eq!(send3["state"]["runtime"], "codex");
    assert_eq!(send3["state"]["model"], "gpt-5.5");
    assert_eq!(send3["state"]["reasoningEffort"], "high");
    {
        let g = mock_rt.state.lock().unwrap();
        assert_eq!(g.created_direct.len(), 3);
        assert_eq!(g.delivered.last().unwrap().target_session_id, sid3);
        assert_eq!(g.model_updates.last().unwrap().0, sid2);
    }
    for _ in 0..30 {
        if mock_rt.state.lock().unwrap().closed.contains(&sid2) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(mock_rt.state.lock().unwrap().closed.contains(&sid2));

    mock_rt.hub.append_event(
        &sid3,
        TerminalActivityEvent::AssistantDelta {
            seq: 0,
            ts: String::new(),
            turn_id: "t36-turn-3".into(),
            item_id: "t36-seg-3".into(),
            delta: "Rebuilt during POST".into(),
        },
    );
    mock_rt.hub.append_event(
        &sid3,
        TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "t36-turn-3".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(12),
        },
    );
    let mut reply3_id = None;
    for _ in 0..30 {
        if let Ok(Ok(ev)) = tokio::time::timeout(Duration::from_millis(200), wire_rx.recv()).await {
            if ev.event_type == "direct_stream_finished" && ev.payload["status"] == "completed" {
                reply3_id = ev.payload["messageId"].as_str().map(ToOwned::to_owned);
                break;
            }
        }
    }
    let reply3 = storage
        .find_message(&direct_room.id, &dch, &reply3_id.unwrap())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply3.content, "Rebuilt during POST");

    // 422 validation error on POST /direct/message still rejects without creating a replacement session or closing sid3.
    mock_rt.state.lock().unwrap().fail_model_update = Some(DomainError::invalid_input(
        "validation_error",
        "invalid model parameter",
    ));
    let (st, send_422) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{dch}/direct/message"),
        Some(json!({
            "publicationId": "t36-pub-422",
            "content": "Should fail with 422",
            "runtime": "codex",
            "model": "bad-model-2",
            "reasoningEffort": "low"
        })),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "resp={send_422}");
    assert_eq!(send_422["code"], "validation_error");
    let (st, state_after_send_422) = send_json(
        &app,
        "GET",
        &format!("/api/channel/{dch}/direct/state"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(state_after_send_422["sessionId"], sid3);
    assert_eq!(state_after_send_422["model"], "gpt-5.5");
    {
        let g = mock_rt.state.lock().unwrap();
        assert_eq!(g.created_direct.len(), 3);
        assert!(!g.closed.contains(&sid3));
    }

    // All 6 chat messages preserved (user1/reply1, user2/reply2, user3/reply3) with zero system_notice rows.
    let all_msgs = storage
        .select_message_window(
            &direct_room.id,
            &dch,
            &conflua_storage::MessageFilter {
                limit: 50,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(all_msgs.len(), 6);
    assert_eq!(
        all_msgs
            .iter()
            .filter(|m| m.message_kind == conflua_domain::models::MessageKind::SystemNotice)
            .count(),
        0
    );

    storage.pool().close().await;
}

#[tokio::test]
async fn project_channel_agent_publish_snapshots_latest_turn_steps_without_self_publish() {
    let (_dir, _storage, _state, app, mock_rt, _direct_room, _direct_ch, _proj_room, proj_ch) =
        setup_direct_app().await;

    let started_ts = (Utc::now() - chrono::Duration::milliseconds(250)).to_rfc3339();
    mock_rt.hub.append_event(
        "sess-proj-agent",
        TerminalActivityEvent::TurnStarted {
            seq: 0,
            ts: started_ts,
            turn_id: "turn-pub-1".into(),
            prompt: Some("Run tests and report".into()),
            has_images: Some(false),
        },
    );
    mock_rt.hub.append_event(
        "sess-proj-agent",
        TerminalActivityEvent::StepFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-pub-1".into(),
            item_id: "cmd-1".into(),
            kind: TerminalStepKind::Command,
            status: TerminalStepStatus::Completed,
            title: Some("cargo test".into()),
            exit_code: Some(0),
            duration_ms: Some(120),
            output: Some("all tests passed".into()),
            truncated: Some(false),
            error: None,
            files: None,
            conflua_summary: None,
        },
    );
    mock_rt.hub.append_event(
        "sess-proj-agent",
        TerminalActivityEvent::StepStarted {
            seq: 0,
            ts: String::new(),
            turn_id: "turn-pub-1".into(),
            item_id: "pub-step".into(),
            kind: TerminalStepKind::Mcp,
            title: "conflua.message_publish".into(),
            server: Some("conflua".into()),
            tool: Some("message_publish".into()),
            input: None,
            conflua_summary: Some(conflua_domain::models::ConfluaMcpSummary {
                tool: "message_publish".into(),
                category: conflua_domain::models::ConfluaMcpCategory::Message,
                action_key: "message_publish".into(),
                fields: std::collections::BTreeMap::new(),
            }),
        },
    );

    let (st, published) = send_json(
        &app,
        "POST",
        &format!("/api/channel/{}/member/m_proj_agent/message", proj_ch.id),
        Some(json!({
            "publicationId": "proj-agent-pub-1",
            "content": "Tests are green.",
            "mentionedMemberIds": ["m_proj_human"]
        })),
        &[("X-Conflua-Session-Id", "sess-proj-agent")],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "resp={published}");
    assert_eq!(published["directMeta"]["turnId"], "turn-pub-1");
    assert_eq!(published["directMeta"]["runtime"], "codex");
    assert!(published["directMeta"]["durationMs"].as_i64().unwrap() > 0);
    let steps = published["directMeta"]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["itemId"], "cmd-1");
    assert_eq!(steps[0]["title"], "cargo test");

    let msg_id = published["id"].as_str().unwrap();
    let (st, loaded) = send_json(
        &app,
        "GET",
        &format!("/api/channel/{}/message/{msg_id}", proj_ch.id),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(loaded["directMeta"]["steps"][0]["itemId"], "cmd-1");
}

#[tokio::test]
async fn direct_chat_survives_restart_when_runtime_reuses_acp_turn_1() {
    use conflua_http::direct_stream::{DirectStreamCoordinator, DirectTurnPersistContext};
    use conflua_runtimes::traits::RuntimeKind;

    let (_dir, storage, _state, _app, _mock_rt, direct_room, direct_ch, _proj_room, _proj_ch) =
        setup_direct_app().await;
    let dch = direct_ch.id.clone();

    storage
        .insert_member(
            &direct_room.id,
            &dch,
            &Member {
                id: "m_direct_acp".into(),
                kind: MemberKind::Agent,
                session_id: None,
                group_id: None,
                name: "Antigravity".into(),
                initials: "AG".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "antigravity".into(),
                observed_at: None,
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let run_once = |coordinator: DirectStreamCoordinator,
                    hub: TerminalHub,
                    reply_text: &'static str,
                    step_title: &'static str| {
        let storage = storage.clone();
        let room_id = direct_room.id.clone();
        let channel_id = dch.clone();
        async move {
            let mut rx = coordinator.subscribe();
            let snap = coordinator
                .start_turn(
                    &hub,
                    "sess-acp-restart".into(),
                    RuntimeKind::Antigravity,
                    Some("gemini-2.5-pro".into()),
                    0,
                    DirectTurnPersistContext {
                        storage,
                        room_id,
                        channel_id: channel_id.clone(),
                        member_id: "m_direct_acp".into(),
                        member_name: "Antigravity".into(),
                        runtime: "antigravity".into(),
                        model: Some("gemini-2.5-pro".into()),
                        reasoning_effort: Some("high".into()),
                    },
                )
                .unwrap();
            let unique_turn_id = snap.turn_id.clone();
            assert!(!unique_turn_id.is_empty());
            assert_ne!(unique_turn_id, "acp-turn-1");

            hub.append_event(
                "sess-acp-restart",
                TerminalActivityEvent::TurnStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: "acp-turn-1".into(),
                    prompt: Some("hi".into()),
                    has_images: Some(false),
                },
            );
            hub.append_event(
                "sess-acp-restart",
                TerminalActivityEvent::ReasoningDelta {
                    seq: 0,
                    ts: String::new(),
                    turn_id: "acp-turn-1".into(),
                    item_id: "r-1".into(),
                    delta: "thinking...".into(),
                },
            );
            hub.append_event(
                "sess-acp-restart",
                TerminalActivityEvent::StepFinished {
                    seq: 0,
                    ts: String::new(),
                    turn_id: "acp-turn-1".into(),
                    item_id: "step-1".into(),
                    kind: TerminalStepKind::Command,
                    status: TerminalStepStatus::Completed,
                    title: Some(step_title.into()),
                    exit_code: Some(0),
                    duration_ms: Some(25),
                    output: Some("ok".into()),
                    truncated: Some(false),
                    error: None,
                    files: None,
                    conflua_summary: None,
                },
            );
            hub.append_event(
                "sess-acp-restart",
                TerminalActivityEvent::AssistantDelta {
                    seq: 0,
                    ts: String::new(),
                    turn_id: "acp-turn-1".into(),
                    item_id: "msg-1".into(),
                    delta: reply_text.into(),
                },
            );
            hub.append_event(
                "sess-acp-restart",
                TerminalActivityEvent::TurnFinished {
                    seq: 0,
                    ts: String::new(),
                    turn_id: "acp-turn-1".into(),
                    status: TerminalTurnStatus::Completed,
                    error: None,
                    duration_ms: Some(80),
                },
            );

            let mut saw_step = false;
            let mut saw_delta = false;
            let mut finished_msg_id = None;
            for _ in 0..30 {
                if let Ok(Ok(ev)) =
                    tokio::time::timeout(Duration::from_millis(300), rx.recv()).await
                {
                    assert_eq!(ev.payload["turnId"], unique_turn_id);
                    if ev.event_type == "direct_stream_step" {
                        saw_step = true;
                    }
                    if ev.event_type == "direct_stream_delta" && ev.payload["content"] == reply_text
                    {
                        saw_delta = true;
                    }
                    if ev.event_type == "direct_stream_finished" {
                        assert_eq!(ev.payload["status"], "completed");
                        finished_msg_id = ev.payload["messageId"].as_str().map(ToOwned::to_owned);
                        break;
                    }
                }
            }
            assert!(saw_step, "expected direct_stream_step");
            assert!(saw_delta, "expected direct_stream_delta");
            (
                unique_turn_id,
                finished_msg_id.expect("expected persisted messageId"),
            )
        }
    };

    // Simulate process #1 (epoch = 0, runtime counter starts at acp-turn-1).
    let (turn_id_1, msg_id_1) = run_once(
        DirectStreamCoordinator::new(),
        TerminalHub::default(),
        "Reply before restart",
        "check step 1",
    )
    .await;

    // Simulate process #2 after restart (fresh coordinator with epoch = 0, runtime resets to acp-turn-1).
    let (turn_id_2, msg_id_2) = run_once(
        DirectStreamCoordinator::new(),
        TerminalHub::default(),
        "Reply after restart",
        "check step 2",
    )
    .await;

    assert_ne!(turn_id_1, turn_id_2);
    assert_ne!(msg_id_1, msg_id_2);

    let m1 = storage
        .find_message(&direct_room.id, &dch, &msg_id_1)
        .await
        .unwrap()
        .unwrap();
    let m2 = storage
        .find_message(&direct_room.id, &dch, &msg_id_2)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(m1.content, "Reply before restart");
    assert_eq!(m2.content, "Reply after restart");
    assert_eq!(
        m1.publication_id.as_deref(),
        Some(format!("direct-turn-{turn_id_1}").as_str())
    );
    assert_eq!(
        m2.publication_id.as_deref(),
        Some(format!("direct-turn-{turn_id_2}").as_str())
    );
    assert_ne!(m1.publication_id, m2.publication_id);
    assert_eq!(
        m1.direct_meta.as_ref().unwrap().turn_id.as_deref(),
        Some(turn_id_1.as_str())
    );
    assert_eq!(
        m2.direct_meta.as_ref().unwrap().turn_id.as_deref(),
        Some(turn_id_2.as_str())
    );
    assert_eq!(m1.direct_meta.as_ref().unwrap().steps.len(), 2);
    assert_eq!(m2.direct_meta.as_ref().unwrap().steps.len(), 2);

    storage.pool().close().await;
}
