use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    Channel, ChannelStatus, HostingMode, Member, MemberKind, Presence, Room, Session, WorkspaceKind,
};
use conflua_http::ports::BoxFuture;
use conflua_http::{build_app, AppConfig, AppState, RuntimeAdapterPort};
use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
use serde_json::{json, Value};
use tempfile::tempdir;
use tower::ServiceExt;

#[derive(Default)]
struct CountingRuntimeAdapter {
    closed_sessions: Mutex<Vec<String>>,
    resumed_sessions: Mutex<Vec<String>>,
    known_sessions: Mutex<Vec<Value>>,
}

impl CountingRuntimeAdapter {
    fn closed(&self) -> Vec<String> {
        self.closed_sessions.lock().unwrap().clone()
    }
}

impl RuntimeAdapterPort for CountingRuntimeAdapter {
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
        let items = self.known_sessions.lock().unwrap().clone();
        Box::pin(async move { Ok(Value::Array(items)) })
    }

    fn find_session<'a>(
        &'a self,
        session_id: &'a str,
        _runtime: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
        let found = self
            .known_sessions
            .lock()
            .unwrap()
            .iter()
            .find(|s| s["sessionId"].as_str() == Some(session_id))
            .cloned();
        Box::pin(async move { Ok(found) })
    }

    fn create_session<'a>(
        &'a self,
        _runtime: &'a str,
        _cwd: &'a str,
        _model: Option<&'a str>,
        _effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async {
            Ok(json!({
                "sessionId": "0194f1c1-9999-7000-8000-000000000001",
                "runtime": "codex",
                "name": "New",
            }))
        })
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.resumed_sessions
            .lock()
            .unwrap()
            .push(session_id.to_string());
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "resumed" })) })
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "not_running" })) })
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        self.closed_sessions
            .lock()
            .unwrap()
            .push(session_id.to_string());
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        let m = model.map(ToOwned::to_owned);
        let e = reasoning_effort.map(ToOwned::to_owned);
        Box::pin(async move {
            Ok(json!({
                "sessionId": sid,
                "provider": "codex",
                "currentModel": m,
                "currentReasoningEffort": e,
                "currentModelReasoningEfforts": [],
                "models": [],
            }))
        })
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
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    if bytes.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("invalid JSON ({e}): {}", String::from_utf8_lossy(&bytes)))
}

async fn send_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    session_header: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(sid) = session_header {
        builder = builder.header("x-conflua-session-id", sid);
    }
    let req = match body {
        Some(payload) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&payload).unwrap()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = read_json(resp).await;
    (status, body)
}

async fn seed_external_fixture(
    storage: &Storage,
    workspace_path: &str,
    room_id: &str,
    ch_id: &str,
    ext_member_id: &str,
    ext_session_id: &str,
) {
    let now = Utc::now();
    storage
        .insert_room(&Room {
            id: room_id.into(),
            name: format!("Room-{room_id}"),
            workspace_path: workspace_path.into(),
            raw_workspace_path: workspace_path.into(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    storage
        .insert_channel(&Channel {
            id: ch_id.into(),
            room_id: room_id.into(),
            name: "Main".into(),
            description: String::new(),
            working_path: workspace_path.into(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(now),
            archived_at: None,
        })
        .await
        .unwrap();
    storage
        .insert_member(
            room_id,
            ch_id,
            &Member {
                id: format!("m_human_{ch_id}"),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "用户".into(),
                initials: "用".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: String::new(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .upsert_session(
            room_id,
            &Session {
                id: ext_session_id.into(),
                name: "ExtSession".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: Some("gpt-5.4".into()),
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(now),
                can_rename: true,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member(
            room_id,
            ch_id,
            &Member {
                id: ext_member_id.into(),
                kind: MemberKind::Agent,
                session_id: Some(ext_session_id.into()),
                group_id: None,
                name: "ExtWorker".into(),
                initials: "E".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: String::new(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: HostingMode::External,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn external_member_guards_mode_transitions_and_inbox_authorization() {
    let dir = tempdir().unwrap();
    let ws = dir.path().join("workspace");
    std::fs::create_dir_all(&ws).unwrap();
    let ws_str = ws.to_string_lossy().to_string();

    let db_path = dir.path().join("external-guards.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));

    let ext_sid = "0194f1c1-1111-7000-8000-000000000101";
    let managed_sid = "0194f1c1-2222-7000-8000-000000000202";
    let busy_sid = "0194f1c1-3333-7000-8000-000000000303";

    let adapter = Arc::new(CountingRuntimeAdapter::default());
    adapter.known_sessions.lock().unwrap().extend([
        json!({"sessionId": ext_sid, "runtime": "codex", "name": "Ext", "cwd": ws_str}),
        json!({"sessionId": managed_sid, "runtime": "codex", "name": "Managed", "cwd": ws_str}),
        json!({"sessionId": busy_sid, "runtime": "codex", "name": "Busy", "cwd": ws_str}),
    ]);

    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(adapter.clone());
    let app = build_app(state);

    seed_external_fixture(&storage, &ws_str, "r_ext", "ch_ext", "m_ext", ext_sid).await;

    let now = Utc::now();
    // Seed an unbound member, an idle managed member, and a busy managed member.
    storage
        .insert_member(
            "r_ext",
            "ch_ext",
            &Member {
                id: "m_unbound".into(),
                kind: MemberKind::Agent,
                session_id: None,
                group_id: None,
                name: "Unbound".into(),
                initials: "U".into(),
                presence: Presence::Offline,
                activity: String::new(),
                activity_source: String::new(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    for (mid, sid, name, presence) in [
        ("m_managed", managed_sid, "ManagedOne", Presence::Available),
        ("m_busy", busy_sid, "BusyOne", Presence::Busy),
    ] {
        storage
            .upsert_session(
                "r_ext",
                &Session {
                    id: sid.into(),
                    name: name.into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: Some("gpt-5.4".into()),
                    reasoning_effort: None,
                    presence,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r_ext",
                "ch_ext",
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some(sid.into()),
                    group_id: None,
                    name: name.into(),
                    initials: "M".into(),
                    presence,
                    activity: String::new(),
                    activity_source: String::new(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    // 1. Validation 422: kind="new" + hostingMode="external" rejected; unbound member -> external rejected.
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/channel/ch_ext/member",
        Some(json!({
            "name": "BadNewExt",
            "hostingMode": "external",
            "session": {"kind": "new", "runtime": "codex", "model": "gpt-5.4"}
        })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    let (st, _) = send_json(
        &app,
        Method::PATCH,
        "/api/channel/ch_ext/member/m_unbound",
        Some(json!({"hostingMode": "external"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // 2. Managed-only controls on external member -> 409 external_member_operation_unsupported.
    for (method, path, body) in [
        (
            Method::POST,
            "/api/channel/ch_ext/member/m_ext/resume",
            None,
        ),
        (
            Method::POST,
            "/api/channel/ch_ext/member/m_ext/close-session",
            None,
        ),
        (
            Method::POST,
            "/api/channel/ch_ext/member/m_ext/interrupt",
            None,
        ),
        (Method::GET, "/api/channel/ch_ext/member/m_ext/model", None),
        (
            Method::PATCH,
            "/api/channel/ch_ext/member/m_ext/model",
            Some(json!({"sessionId": ext_sid, "model": "gpt-5.4"})),
        ),
        (
            Method::GET,
            "/api/channel/ch_ext/member/m_ext/terminal/stream",
            None,
        ),
    ] {
        let (st, payload) = send_json(&app, method.clone(), path, body, None).await;
        assert_eq!(st, StatusCode::CONFLICT, "expected 409 for {method} {path}");
        assert_eq!(payload["code"], "external_member_operation_unsupported");
    }

    // 3. POST /clear preserves external member (removedMembers == 0).
    let (st, cleared) = send_json(
        &app,
        Method::POST,
        "/api/channel/ch_ext/clear",
        Some(json!({})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cleared["removedMembers"], 0);
    let (st, tree) = send_json(
        &app,
        Method::GET,
        "/api/channel/ch_ext/member/tree",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(tree["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == "m_ext"));

    // 4. Managed member touched via X-Conflua-Session-Id rejects POST /resume with 409 external_session_active.
    let (st, _) = send_json(
        &app,
        Method::GET,
        "/api/channel/ch_ext/task",
        None,
        Some(managed_sid),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, resume_err) = send_json(
        &app,
        Method::POST,
        "/api/channel/ch_ext/member/m_managed/resume",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(resume_err["code"], "external_session_active");

    // 5. Busy managed member rejects switching to external with 409 member_busy.
    let (st, busy_err) = send_json(
        &app,
        Method::PATCH,
        "/api/channel/ch_ext/member/m_busy",
        Some(json!({"hostingMode": "external"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(busy_err["code"], "member_busy");

    // 6. external <-> managed mode transitions and unbind resetting hostingMode back to managed.
    let (st, to_managed) = send_json(
        &app,
        Method::PATCH,
        "/api/channel/ch_ext/member/m_ext",
        Some(json!({"hostingMode": "managed"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(to_managed["hostingMode"], "managed");

    let (st, back_ext) = send_json(
        &app,
        Method::PATCH,
        "/api/channel/ch_ext/member/m_ext",
        Some(json!({"hostingMode": "external"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(back_ext["hostingMode"], "external");

    // Cross-member inbox access -> 403 inbox_member_mismatch.
    let (st, mismatch) = send_json(
        &app,
        Method::GET,
        "/api/channel/ch_ext/member/m_ext/inbox",
        None,
        Some(managed_sid),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(mismatch["code"], "inbox_member_mismatch");

    // Publish a message targeting m_ext (creates a pull delivery), archive channel,
    // verify GET /inbox -> 200 and POST /inbox/ack -> 409 channel_archived.
    let (st, pub_msg) = send_json(
        &app,
        Method::POST,
        "/api/channel/ch_ext/message",
        Some(json!({
            "content": "hello archived",
            "publicationId": "pub_arch_1",
            "mentionedMemberIds": ["m_ext"]
        })),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let del_id = pub_msg["deliveries"][0]["id"].as_str().unwrap().to_string();

    // Unbind a second external member resets hostingMode to managed.
    let (st, m_to_unbind) = send_json(
        &app,
        Method::PATCH,
        "/api/channel/ch_ext/member/m_managed",
        Some(json!({"hostingMode": "external"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(m_to_unbind["hostingMode"], "external");

    let (st, unbound) = send_json(
        &app,
        Method::POST,
        "/api/channel/ch_ext/member/m_managed/unbind",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(unbound["hostingMode"], "managed");
    assert!(unbound["sessionId"].is_null());

    // Archive ch_ext with closeSession=true -> external session MUST NOT be closed!
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/channel/ch_ext/archive",
        Some(json!({"closeSession": true})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        !adapter.closed().iter().any(|s| s == ext_sid),
        "archiving channel with closeSession=true must never close external session"
    );

    // Archived channel allows GET /inbox (200) and rejects POST /inbox/ack (409 channel_archived).
    let (st, inbox_resp) = send_json(
        &app,
        Method::GET,
        "/api/channel/ch_ext/member/m_ext/inbox",
        None,
        Some(ext_sid),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(inbox_resp["items"].as_array().unwrap().len(), 1);

    let (st, ack_err) = send_json(
        &app,
        Method::POST,
        "/api/channel/ch_ext/member/m_ext/inbox/ack",
        Some(json!({"deliveryIds": [del_id]})),
        Some(ext_sid),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(ack_err["code"], "channel_archived");
}

#[tokio::test]
async fn delete_and_remove_operations_never_close_external_sessions() {
    let dir = tempdir().unwrap();
    let ws_a = dir.path().join("ws-a");
    let ws_b = dir.path().join("ws-b");
    let ws_c = dir.path().join("ws-c");
    for ws in [&ws_a, &ws_b, &ws_c] {
        std::fs::create_dir_all(ws).unwrap();
    }
    let ws_a_str = ws_a.to_string_lossy().to_string();
    let ws_b_str = ws_b.to_string_lossy().to_string();
    let ws_c_str = ws_c.to_string_lossy().to_string();

    let db_path = dir.path().join("external-delete-safety.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));

    let adapter = Arc::new(CountingRuntimeAdapter::default());
    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(adapter.clone());
    let app = build_app(state);

    // Case A: DELETE /member/{id}?closeSession=true
    let sid_member = "0194f1c1-4444-7000-8000-000000000001";
    seed_external_fixture(
        &storage, &ws_a_str, "r_del_a", "ch_del_a", "m_del_a", sid_member,
    )
    .await;
    let (st, _) = send_json(
        &app,
        Method::DELETE,
        "/api/channel/ch_del_a/member/m_del_a?closeSession=true",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Case B: DELETE /member/group/{id}?closeSession=true (with external member inside group)
    let sid_group = "0194f1c1-4444-7000-8000-000000000002";
    seed_external_fixture(
        &storage, &ws_b_str, "r_del_b", "ch_del_b", "m_del_b", sid_group,
    )
    .await;
    let (st, grp) = send_json(
        &app,
        Method::POST,
        "/api/channel/ch_del_b/member/group",
        Some(json!({"name": "ExtGroup"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let grp_id = grp["id"].as_str().unwrap();
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        "/api/channel/ch_del_b/member/m_del_b",
        Some(json!({"groupId": grp_id})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        Method::DELETE,
        &format!(
            "/api/channel/ch_del_b/member/group/{grp_id}?confirmContents=true&closeSession=true"
        ),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // Case C: DELETE /channel/{id} with closeSession=true
    let sid_ch = "0194f1c1-4444-7000-8000-000000000003";
    seed_external_fixture(
        &storage,
        &ws_c_str,
        "r_del_c",
        "ch_del_c_def",
        "m_del_c_def",
        sid_ch,
    )
    .await;
    let now = Utc::now();
    let sid_ch_custom = "0194f1c1-4444-7000-8000-000000000004";
    storage
        .insert_channel(&Channel {
            id: "ch_del_c_custom".into(),
            room_id: "r_del_c".into(),
            name: "SubChannel".into(),
            description: String::new(),
            working_path: ws_c_str.clone(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(now),
            archived_at: None,
        })
        .await
        .unwrap();
    storage
        .upsert_session(
            "r_del_c",
            &Session {
                id: sid_ch_custom.into(),
                name: "ExtCustom".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: Some("gpt-5.4".into()),
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(now),
                can_rename: true,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member(
            "r_del_c",
            "ch_del_c_custom",
            &Member {
                id: "m_del_c_custom".into(),
                kind: MemberKind::Agent,
                session_id: Some(sid_ch_custom.into()),
                group_id: None,
                name: "ExtSub".into(),
                initials: "S".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: String::new(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: HostingMode::External,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    let (st, _) = send_json(
        &app,
        Method::DELETE,
        "/api/channel/ch_del_c_custom",
        Some(json!({"closeSession": true})),
        None,
    )
    .await;
    assert!(st.is_success(), "expected 2xx for DELETE channel, got {st}");

    // Case D: DELETE /room/{id} with closeSession=true
    let (st, _) = send_json(
        &app,
        Method::DELETE,
        "/api/room/r_del_c",
        Some(json!({"closeSession": true})),
        None,
    )
    .await;
    assert!(st.is_success(), "expected 2xx for DELETE room, got {st}");

    assert!(
        adapter.closed().is_empty(),
        "external sessions must never be closed by member/group/channel/room deletion, got {:?}",
        adapter.closed()
    );
}
