use axum::http::StatusCode;
use axum::Router;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Member, MemberGroup, MemberKind, Presence, Session};
#[cfg(unix)]
use conflua_storage::repo::member_ops::normalize_workspace_identity;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::state::AppState;

use crate::ports::{BoxFuture, NoopRuntimeAdapterPort, RuntimeAdapterPort};
use axum::body::Body;
use axum::http::{header, Request};
use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use tower::ServiceExt;

#[derive(Default)]
struct RecordingRuntimeAdapter {
    closed_sessions: Mutex<Vec<String>>,
    sessions: Mutex<Vec<Value>>,
}

impl RuntimeAdapterPort for RecordingRuntimeAdapter {
    fn list_models<'a>(
        &'a self,
        runtime: &'a str,
        session_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        NoopRuntimeAdapterPort.list_models(runtime, session_id)
    }

    fn list_sessions<'a>(
        &'a self,
        _runtime: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let items = self.sessions.lock().unwrap().clone();
        Box::pin(async move { Ok(Value::Array(items)) })
    }

    fn find_session<'a>(
        &'a self,
        session_id: &'a str,
        _runtime: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
        let items = self.sessions.lock().unwrap().clone();
        let sid = session_id.to_string();
        Box::pin(async move {
            Ok(items.into_iter().find(|item| {
                item.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.eq_ignore_ascii_case(&sid))
            }))
        })
    }

    fn create_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        NoopRuntimeAdapterPort.resume_session(session_id, cwd)
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        NoopRuntimeAdapterPort.interrupt_session(session_id)
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        self.closed_sessions.lock().unwrap().push(sid.clone());
        Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
    }

    fn list_member_mcp<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        NoopRuntimeAdapterPort.list_member_mcp(session_id)
    }

    fn list_channel_skills<'a>(
        &'a self,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Value, DomainError>> {
        NoopRuntimeAdapterPort.list_channel_skills(cwd)
    }

    fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
        NoopRuntimeAdapterPort.apply_codex_proxy()
    }
}

async fn setup_app() -> (
    tempfile::TempDir,
    Storage,
    Arc<RecordingRuntimeAdapter>,
    Router,
) {
    let dir = tempdir().unwrap();
    let db = dir.path().join("members_http.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();
    let ws = dir.path().to_string_lossy().to_string();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: ws.clone(),
            raw_workspace_path: ws.clone(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    for (cid, name, is_def) in [("c1", "default", true), ("c2", "dev", false)] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: "r1".into(),
                name: name.into(),
                description: String::new(),
                working_path: ws.clone(),
                is_default: is_def,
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
    }
    let adapter = Arc::new(RecordingRuntimeAdapter::default());
    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(adapter.clone());
    let app = crate::build_app(state);
    (dir, storage, adapter, app)
}

async fn json_req(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let req_body = match body {
        Some(v) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app
        .clone()
        .oneshot(builder.body(req_body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, val)
}

#[tokio::test]
async fn member_update_migration_partial_rename_and_session_close_linkage() {
    let (dir, storage, adapter, app) = setup_app().await;
    let ws = dir.path().to_string_lossy().to_string();
    let now = Utc::now();
    let sess_agy = "11111111-1111-4111-8111-111111111111";
    let sess_keep = "22222222-2222-4222-8222-222222222222";
    adapter.sessions.lock().unwrap().extend([
        json!({
            "id": sess_agy,
            "provider": "antigravity",
            "runtime": "antigravity",
            "name": "agy-1",
            "status": "idle",
            "archived": false,
            "cwd": ws,
        }),
        json!({
            "id": sess_keep,
            "provider": "antigravity",
            "runtime": "antigravity",
            "name": "keep-1",
            "status": "idle",
            "archived": false,
            "cwd": ws,
        }),
    ]);

    // Create group g1 and nested g2 in c1
    let (st, g1) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/group",
        Some(json!({ "name": "G1" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let g1_id = g1["id"].as_str().unwrap().to_string();

    // Create member m1 in g1
    let (st, m1) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member",
        Some(json!({ "name": "Alice", "groupId": g1_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let m1_id = m1["id"].as_str().unwrap().to_string();

    // Reject invalid name with whitespace
    let (st, err) = json_req(
        &app,
        "PATCH",
        &format!("/api/channel/c1/member/{m1_id}"),
        Some(json!({ "name": "bad name" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    // Reject unknown field (extra="forbid" parity with Python UpdateMember)
    let (st, err) = json_req(
        &app,
        "PATCH",
        &format!("/api/channel/c1/member/{m1_id}"),
        Some(json!({ "clearGroup": true })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    // Clear group via explicit groupId: null, then restore to g1_id
    let (st, cleared) = json_req(
        &app,
        "PATCH",
        &format!("/api/channel/c1/member/{m1_id}"),
        Some(json!({ "groupId": null })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(cleared["groupId"].is_null());
    let (st, restored) = json_req(
        &app,
        "PATCH",
        &format!("/api/channel/c1/member/{m1_id}"),
        Some(json!({ "groupId": g1_id })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(restored["groupId"], g1_id);

    // Bind an antigravity session (non-codex -> sessionName unsupported)
    storage
        .upsert_session(
            "r1",
            &Session {
                id: sess_agy.into(),
                name: "agy-1".into(),
                provider: "antigravity".into(),
                runtime: "antigravity".into(),
                model: None,
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(now),
                can_rename: false,
            },
        )
        .await
        .unwrap();
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c1/member/{m1_id}/bind"),
        Some(json!({ "sessionId": sess_agy, "runtime": "antigravity" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // Update member name + sessionName on non-codex -> 409 member_update_partial!
    let (st, partial) = json_req(
        &app,
        "PATCH",
        &format!("/api/channel/c1/member/{m1_id}"),
        Some(json!({ "name": "Alice2", "sessionName": "NewTitle" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(partial["code"], "member_update_partial");
    assert_eq!(partial["outcome"], "partial");
    assert_eq!(partial["details"]["member"]["name"], "Alice2");
    assert_eq!(
        partial["details"]["sessionRenameError"]["code"],
        "session_rename_unsupported"
    );

    // Migrate m1 -> c2 (clears group, does NOT close session)
    let (st, migrated) = json_req(
        &app,
        "PATCH",
        &format!("/api/channel/c1/member/{m1_id}"),
        Some(json!({ "targetChannelId": "c2" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(migrated["channelId"], "c2");
    assert!(migrated["groupId"].is_null());
    assert_eq!(migrated["sessionId"], sess_agy);
    assert!(adapter.closed_sessions.lock().unwrap().is_empty());
    let migrated_id = migrated["id"].as_str().unwrap().to_string();

    // Also bind sess_agy in c1 inside g1 so we can test shared session protection
    let (st, m_shared) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member",
        Some(json!({ "name": "SharedBot", "groupId": g1_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let m_shared_id = m_shared["id"].as_str().unwrap().to_string();
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c1/member/{m_shared_id}/bind"),
        Some(json!({ "sessionId": sess_agy, "runtime": "antigravity" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // DELETE group without confirm_contents -> 409 member_group_not_empty
    let (st, err) = json_req(
        &app,
        "DELETE",
        &format!("/api/channel/c1/member/group/{g1_id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "member_group_not_empty");

    // DELETE group with confirm_contents=true&close_session=true:
    // sess_agy is STILL bound in c2 -> must NOT close session!
    let (st, _) = json_req(
        &app,
        "DELETE",
        &format!("/api/channel/c1/member/group/{g1_id}?confirm_contents=true&close_session=true"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert!(adapter.closed_sessions.lock().unwrap().is_empty());

    // Plain DELETE /member/{id} must NOT close its bound session (preserves session).
    let (st, m_plain) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member",
        Some(json!({ "name": "KeepSessionBot" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let m_plain_id = m_plain["id"].as_str().unwrap().to_string();
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c1/member/{m_plain_id}/bind"),
        Some(json!({ "sessionId": sess_keep, "runtime": "antigravity" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, plain_del) = json_req(
        &app,
        "DELETE",
        &format!("/api/channel/c1/member/{m_plain_id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(plain_del.get("sessionClose").is_none());
    assert!(adapter.closed_sessions.lock().unwrap().is_empty());

    // Now POST /remove on the last binding in c2 with default closeSession=true -> MUST close sess_agy!
    let (st, removed_resp) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c2/member/{migrated_id}/remove"),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(removed_resp["sessionClose"]["sessionId"], sess_agy);
    assert_eq!(removed_resp["sessionClose"]["status"], "closed");
    assert_eq!(*adapter.closed_sessions.lock().unwrap(), vec![sess_agy]);
}

#[tokio::test]
async fn member_add_bind_archived_guards_and_session_control_contracts() {
    #[derive(Default)]
    struct FullMockAdapter {
        closed: Mutex<Vec<String>>,
        created_counter: Mutex<u64>,
        sessions: Mutex<Vec<Value>>,
    }

    impl RuntimeAdapterPort for FullMockAdapter {
        fn list_models<'a>(
            &'a self,
            runtime: &'a str,
            session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_models(runtime, session_id)
        }

        fn list_sessions<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let list = self.sessions.lock().unwrap().clone();
            Box::pin(async move { Ok(Value::Array(list)) })
        }

        fn find_session<'a>(
            &'a self,
            session_id: &'a str,
            _runtime: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
            let list = self.sessions.lock().unwrap().clone();
            let sid = session_id.to_string();
            Box::pin(async move {
                Ok(list.into_iter().find(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id.eq_ignore_ascii_case(&sid))
                }))
            })
        }

        fn create_session<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
            model: Option<&'a str>,
            effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let mut cnt = self.created_counter.lock().unwrap();
            *cnt += 1;
            let id = format!("00000000-0000-4000-8000-0000000000{:02}", *cnt);
            let rt = runtime.to_string();
            let cwd_s = cwd.to_string();
            let m = model.unwrap_or("gpt-5.4").to_string();
            let e = effort.map(ToOwned::to_owned);
            let entry = json!({
                "id": id,
                "provider": "openai",
                "runtime": rt,
                "name": "New Mock Session",
                "status": "idle",
                "archived": false,
                "model": m,
                "reasoningEffort": e,
                "cwd": cwd_s,
            });
            self.sessions.lock().unwrap().push(entry.clone());
            Box::pin(async move { Ok(entry) })
        }

        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            let cwd_s = cwd.to_string();
            Box::pin(async move {
                Ok(json!({
                    "id": sid,
                    "provider": "openai",
                    "runtime": "codex",
                    "name": "Resumed Session",
                    "status": "idle",
                    "cwd": cwd_s,
                }))
            })
        }

        fn interrupt_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.interrupt_session(session_id)
        }

        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            self.closed.lock().unwrap().push(sid.clone());
            Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
        }

        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            model: Option<&'a str>,
            reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
        }

        fn list_member_mcp<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_member_mcp(session_id)
        }

        fn list_channel_skills<'a>(
            &'a self,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_channel_skills(cwd)
        }

        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            NoopRuntimeAdapterPort.apply_codex_proxy()
        }
    }

    let dir = tempdir().unwrap();
    let db = dir.path().join("phase2_members.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();
    let ws = dir.path().to_string_lossy().to_string();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: ws.clone(),
            raw_workspace_path: ws.clone(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    for (cid, name, is_def, status) in [
        ("c1", "default", true, ChannelStatus::Active),
        ("c2", "dev", false, ChannelStatus::Active),
        ("c_arch", "arch", false, ChannelStatus::Archived),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: "r1".into(),
                name: name.into(),
                description: String::new(),
                working_path: ws.clone(),
                is_default: is_def,
                status,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: (status == ChannelStatus::Archived).then_some(now),
            })
            .await
            .unwrap();
    }
    storage
        .insert_member(
            "r1",
            "c1",
            &Member {
                id: "u1".into(),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "用户".into(),
                initials: "用".into(),
                presence: Presence::Available,
                activity: "online".into(),
                activity_source: "user".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member_group(&MemberGroup {
            id: "g_arch".into(),
            room_id: "r1".into(),
            channel_id: "c_arch".into(),
            name: "ExistingArchGroup".into(),
            parent_group_id: None,
            deleted_at: None,
        })
        .await
        .unwrap();

    let adapter = Arc::new(FullMockAdapter::default());
    adapter.sessions.lock().unwrap().push(json!({
        "id": "11111111-1111-4111-8111-111111111111",
        "provider": "openai",
        "runtime": "codex",
        "name": "Existing Session",
        "status": "idle",
        "archived": false,
        "model": "gpt-5.4",
        "cwd": ws,
    }));
    adapter.sessions.lock().unwrap().push(json!({
        "id": "22222222-2222-4222-8222-222222222222",
        "provider": "openai",
        "runtime": "codex",
        "name": "Wrong Dir Session",
        "status": "idle",
        "archived": false,
        "model": "gpt-5.4",
        "cwd": "/tmp/some-other-dir-for-mismatch",
    }));

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(adapter.clone());
    let app = crate::build_app(state);

    // 1. Archived channel rejects group create & update with 409 channel_archived
    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c_arch/member/group",
        Some(json!({ "name": "Nope" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "channel_archived");

    let (st, err) = json_req(
        &app,
        "PATCH",
        "/api/channel/c_arch/member/group/g_arch",
        Some(json!({ "name": "Nope2" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "channel_archived");

    // 2. POST /member/add with kind="new" creates session and returns 201 ChangedMember
    let (st, added_new) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/add",
        Some(json!({
            "name": "NewBot",
            "session": { "kind": "new", "model": "gpt-5.4", "runtime": "codex" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(added_new["name"], "NewBot");
    assert!(added_new["metadata"]["room"]["id"] == "r1");
    let new_sid = added_new["sessionId"].as_str().unwrap().to_string();
    let new_mid = added_new["id"].as_str().unwrap().to_string();

    // POST /member/add with kind="existing" (matching cwd) -> 201
    let (st, added_existing) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/add",
        Some(json!({
            "name": "ExistingBot",
            "session": {
                "kind": "existing",
                "id": "11111111-1111-4111-8111-111111111111",
                "runtime": "codex"
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(
        added_existing["sessionId"],
        "11111111-1111-4111-8111-111111111111"
    );

    // Duplicate session in same channel -> 409 member_session_conflict
    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/add",
        Some(json!({
            "name": "DupSessBot",
            "session": {
                "kind": "existing",
                "id": "11111111-1111-4111-8111-111111111111",
                "runtime": "codex"
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "member_session_conflict");

    // Mismatched cwd -> 409 session_directory_mismatch
    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/add",
        Some(json!({
            "name": "WrongDirBot",
            "session": {
                "kind": "existing",
                "id": "22222222-2222-4222-8222-222222222222",
                "runtime": "codex"
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "session_directory_mismatch");

    // 3. POST /bind rejects human member (409) and archived channel (409)
    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/u1/bind",
        Some(json!({ "sessionId": "11111111-1111-4111-8111-111111111111" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "human_member_bind_forbidden");

    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c_arch/member/any/bind",
        Some(json!({ "sessionId": "11111111-1111-4111-8111-111111111111" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "channel_archived");

    // Bind new_sid into c2 too (shared across c1 & c2)
    let (st, c2_m) = json_req(
        &app,
        "POST",
        "/api/channel/c2/member",
        Some(json!({ "name": "C2Peer" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let c2_mid = c2_m["id"].as_str().unwrap().to_string();
    let (st, bound_c2) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c2/member/{c2_mid}/bind"),
        Some(json!({ "sessionId": new_sid, "runtime": "codex" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert!(bound_c2["metadata"]["room"]["id"] == "r1");

    // 4. PATCH /api/session/{id} rejects non-codex with 400 session_rename_unsupported
    storage
        .upsert_session(
            "r1",
            &Session {
                id: "33333333-3333-4333-8333-333333333333".into(),
                name: "Agy".into(),
                provider: "antigravity".into(),
                runtime: "antigravity".into(),
                model: None,
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(now),
                can_rename: false,
            },
        )
        .await
        .unwrap();
    let (st, err) = json_req(
        &app,
        "PATCH",
        "/api/session/33333333-3333-4333-8333-333333333333",
        Some(json!({ "name": "NewName" })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["code"], "session_rename_unsupported");

    // 5. POST /api/session/{id}/close rejects query params (422) & active bindings (409)
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/session/{new_sid}/close?force=true"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    let (st, err) = json_req(&app, "POST", &format!("/api/session/{new_sid}/close"), None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "session_bound_elsewhere");
    assert_eq!(err["bindings"].as_array().unwrap().len(), 2);

    // 6. POST /member/{id}/close-session closes session, marks ALL bound members offline, returns ChangedMember
    let (st, closed_m) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c1/member/{new_mid}/close-session"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(closed_m["id"], new_mid);
    assert_eq!(closed_m["presence"], "offline");
    assert!(closed_m["metadata"]["room"]["id"] == "r1");
    assert_eq!(
        storage
            .find_member("r1", "c2", &c2_mid)
            .await
            .unwrap()
            .unwrap()
            .presence,
        Presence::Offline
    );

    // POST /member/{id}/resume marks member available and returns ChangedMember
    let (st, resumed_m) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c1/member/{new_mid}/resume"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(resumed_m["id"], new_mid);
    assert_eq!(resumed_m["presence"], "available");
    assert!(resumed_m["metadata"]["room"]["id"] == "r1");

    // Unbind both members, then POST /api/session/{id}/close succeeds with 200 closed
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c1/member/{new_mid}/unbind"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c2/member/{c2_mid}/unbind"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, closed_s) =
        json_req(&app, "POST", &format!("/api/session/{new_sid}/close"), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(closed_s["status"], "closed");
    assert_eq!(
        storage
            .find_session("r1", &new_sid)
            .await
            .unwrap()
            .unwrap()
            .presence,
        Presence::Offline
    );
}

#[tokio::test]
async fn phase3_unbind_member_guards_and_new_session_partial_failures() {
    use crate::ports::{BoxFuture, NoopRuntimeAdapterPort, RuntimeAdapterPort};
    use axum::body::Body;
    use axum::http::{header, Request};
    use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use std::sync::{Arc, Mutex};
    use tempfile::tempdir;
    use tower::ServiceExt;

    enum FailAfterCreate {
        ClosePool,
        InsertSameNameMember {
            storage: Storage,
            room_id: String,
            channel_id: String,
            name: String,
        },
    }

    struct Phase3StubAdapter {
        session_id: String,
        action: Mutex<Option<FailAfterCreate>>,
        pool_to_close: Mutex<Option<DbPool>>,
    }

    impl RuntimeAdapterPort for Phase3StubAdapter {
        fn list_models<'a>(
            &'a self,
            runtime: &'a str,
            session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_models(runtime, session_id)
        }

        fn list_sessions<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_sessions(runtime, cwd)
        }

        fn create_session<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
            model: Option<&'a str>,
            _reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let sid = self.session_id.clone();
            let rt = runtime.to_string();
            let cwd_s = cwd.to_string();
            let mdl = model.unwrap_or("gpt-5.4").to_string();
            let action = self.action.lock().unwrap().take();
            let pool_opt = self.pool_to_close.lock().unwrap().take();
            Box::pin(async move {
                if let Some(act) = action {
                    match act {
                        FailAfterCreate::ClosePool => {
                            if let Some(DbPool::Sqlite(p)) = pool_opt {
                                p.close().await;
                            }
                        }
                        FailAfterCreate::InsertSameNameMember {
                            storage,
                            room_id,
                            channel_id,
                            name,
                        } => {
                            storage
                                .insert_member(
                                    &room_id,
                                    &channel_id,
                                    &Member {
                                        id: "m-race-dup".into(),
                                        kind: MemberKind::Agent,
                                        session_id: None,
                                        group_id: None,
                                        name,
                                        initials: "RD".into(),
                                        presence: Presence::Unknown,
                                        activity: "未绑定会话".into(),
                                        activity_source: "member".into(),
                                        observed_at: Some(Utc::now()),
                                        deleted_at: None,
                                        hosting_mode: conflua_domain::models::HostingMode::Managed,
                                        last_external_seen_at: None,
                                    },
                                )
                                .await
                                .unwrap();
                        }
                    }
                }
                Ok(json!({
                    "id": sid,
                    "provider": "openai",
                    "runtime": rt,
                    "name": "Created Session",
                    "status": "idle",
                    "model": mdl,
                    "cwd": cwd_s,
                }))
            })
        }

        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.resume_session(session_id, cwd)
        }

        fn interrupt_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.interrupt_session(session_id)
        }

        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.close_session(session_id)
        }

        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            model: Option<&'a str>,
            reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
        }

        fn list_member_mcp<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_member_mcp(session_id)
        }

        fn list_channel_skills<'a>(
            &'a self,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_channel_skills(cwd)
        }

        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            NoopRuntimeAdapterPort.apply_codex_proxy()
        }
    }

    let dir = tempdir().unwrap();
    let db = dir.path().join("phase3_members.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();
    let ws = dir.path().to_string_lossy().to_string();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: ws.clone(),
            raw_workspace_path: ws.clone(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    for (cid, name, is_def, status) in [
        ("c1", "default", true, ChannelStatus::Active),
        ("c_arch", "arch", false, ChannelStatus::Archived),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: "r1".into(),
                name: name.into(),
                description: String::new(),
                working_path: ws.clone(),
                is_default: is_def,
                status,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: (status == ChannelStatus::Archived).then_some(now),
            })
            .await
            .unwrap();
    }

    storage
        .upsert_session(
            "r1",
            &Session {
                id: "sess-bound".into(),
                name: "Bound".into(),
                provider: "openai".into(),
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
    for (cid, mid, kind, sid, name) in [
        ("c1", "m-human", MemberKind::Human, None, "用户"),
        ("c1", "m-unbound", MemberKind::Agent, None, "IdleBot"),
        (
            "c1",
            "m-bound",
            MemberKind::Agent,
            Some("sess-bound".to_string()),
            "BoundBot",
        ),
        (
            "c_arch",
            "m-arch-bound",
            MemberKind::Agent,
            Some("sess-bound".to_string()),
            "ArchBot",
        ),
    ] {
        storage
            .insert_member(
                "r1",
                cid,
                &Member {
                    id: mid.into(),
                    kind,
                    session_id: sid,
                    group_id: None,
                    name: name.into(),
                    initials: "MB".into(),
                    presence: Presence::Available,
                    activity: "空闲".into(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();
    let app = crate::build_app(state);

    let json_req = |app: &Router, method: &str, uri: &str, body: Option<Value>| {
        let app = app.clone();
        let method = method.to_string();
        let uri = uri.to_string();
        async move {
            let mut builder = Request::builder().method(method.as_str()).uri(&uri);
            let req = if let Some(b) = body {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                builder.body(Body::from(b.to_string())).unwrap()
            } else {
                builder.body(Body::empty()).unwrap()
            };
            let resp = app.oneshot(req).await.unwrap();
            let st = resp.status();
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap();
            let val: Value = serde_json::from_slice(&bytes).unwrap_or(json!({}));
            (st, val)
        }
    };

    // 1. unbind guards & ChangedMember contract
    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c_arch/member/m-arch-bound/unbind",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "channel_archived");

    let (st, err) = json_req(&app, "POST", "/api/channel/c1/member/m-human/unbind", None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "human_member_unbind_forbidden");

    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/m-unbound/unbind",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "member_not_bound");

    let before_events = storage
        .list_room_events_after("r1", "c1", 0, 50)
        .await
        .unwrap()
        .len();
    let (st, unbound) = json_req(&app, "POST", "/api/channel/c1/member/m-bound/unbind", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(unbound["id"], "m-bound");
    assert!(unbound["sessionId"].is_null());
    assert_eq!(unbound["presence"], "unknown");
    assert_eq!(unbound["activity"], "未绑定会话");
    assert_eq!(unbound["activitySource"], "member");
    assert!(unbound["observedAt"].as_str().is_some());
    assert_eq!(unbound["metadata"]["room"]["id"], "r1");
    let after_events = storage
        .list_room_events_after("r1", "c1", 0, 50)
        .await
        .unwrap()
        .len();
    assert!(after_events > before_events);

    // Second unbind on the now-unbound member must return 409 member_not_bound
    let (st, err) = json_req(&app, "POST", "/api/channel/c1/member/m-bound/unbind", None).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "member_not_bound");

    // 2. interrupt & GET/PATCH model archived + human/unbound guards
    for (method, uri, body) in [
        (
            "POST",
            "/api/channel/c_arch/member/m-arch-bound/interrupt",
            None,
        ),
        ("GET", "/api/channel/c_arch/member/m-arch-bound/model", None),
        (
            "PATCH",
            "/api/channel/c_arch/member/m-arch-bound/model",
            Some(
                json!({ "sessionId": "11111111-1111-4111-8111-111111111111", "model": "gpt-5.4" }),
            ),
        ),
    ] {
        let (st, err) = json_req(&app, method, uri, body).await;
        assert_eq!(st, StatusCode::CONFLICT, "{method} {uri}");
        assert_eq!(err["code"], "channel_archived", "{method} {uri}");
    }

    for mid in ["m-human", "m-unbound"] {
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{mid}/interrupt"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "member_interrupt_unsupported");

        let (st, err) = json_req(
            &app,
            "GET",
            &format!("/api/channel/c1/member/{mid}/model"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "member_model_unsupported");

        let (st, err) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/c1/member/{mid}/model"),
            Some(
                json!({ "sessionId": "11111111-1111-4111-8111-111111111111", "model": "gpt-5.4" }),
            ),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "member_model_unsupported");
    }

    // 3a. add_member (kind=new) insert_member failure -> 503 member_add_failed (outcome=partial)
    let adapter_insert_fail = Arc::new(Phase3StubAdapter {
        session_id: "55555555-5555-4555-8555-555555555555".into(),
        action: Mutex::new(Some(FailAfterCreate::InsertSameNameMember {
            storage: storage.clone(),
            room_id: "r1".into(),
            channel_id: "c1".into(),
            name: "RaceBot".into(),
        })),
        pool_to_close: Mutex::new(None),
    });
    let state_insert_fail = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(adapter_insert_fail);
    let app_insert_fail = crate::build_app(state_insert_fail);
    let (st, err) = json_req(
        &app_insert_fail,
        "POST",
        "/api/channel/c1/member/add",
        Some(json!({
            "name": "RaceBot",
            "session": { "kind": "new", "model": "gpt-5.4", "runtime": "codex" },
        })),
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(err["code"], "member_add_failed");
    assert_eq!(err["outcome"], "partial");
    assert_eq!(err["sessionId"], "55555555-5555-4555-8555-555555555555");

    // 3b. add_member (kind=new) upsert_session failure -> 503 member_add_failed (outcome=partial)
    let db2 = dir.path().join("phase3_upsert_fail.db");
    let pool2 = open_sqlite_pool(Some(&db2), 5000, 4).await.unwrap();
    migrate_sqlite(&pool2).await.unwrap();
    let storage2 = Storage::new(DbPool::Sqlite(pool2.clone()));
    storage2
        .insert_room(&Room {
            id: "r2".into(),
            name: "room2".into(),
            workspace_path: ws.clone(),
            raw_workspace_path: ws.clone(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    storage2
        .insert_channel(&Channel {
            id: "c2".into(),
            room_id: "r2".into(),
            name: "default".into(),
            description: String::new(),
            working_path: ws.clone(),
            is_default: true,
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
    let adapter_upsert_fail = Arc::new(Phase3StubAdapter {
        session_id: "66666666-6666-4666-8666-666666666666".into(),
        action: Mutex::new(Some(FailAfterCreate::ClosePool)),
        pool_to_close: Mutex::new(Some(DbPool::Sqlite(pool2))),
    });
    let state_upsert_fail = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage2,
    )
    .unwrap()
    .with_runtime_adapter(adapter_upsert_fail);
    let app_upsert_fail = crate::build_app(state_upsert_fail);
    let (st, err) = json_req(
        &app_upsert_fail,
        "POST",
        "/api/channel/c2/member/add",
        Some(json!({
            "name": "UpsertFailBot",
            "session": { "kind": "new", "model": "gpt-5.4", "runtime": "codex" },
        })),
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(err["code"], "member_add_failed");
    assert_eq!(err["outcome"], "partial");
    assert_eq!(err["sessionId"], "66666666-6666-4666-8666-666666666666");
}

#[cfg(unix)]
#[tokio::test]
async fn symlink_workspace_paths_match_for_candidates_add_existing_and_bind_member() {
    use crate::ports::{BoxFuture, NoopRuntimeAdapterPort, RuntimeAdapterPort};
    use conflua_domain::models::{Channel, ChannelStatus, Room, Session, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use std::os::unix::fs::symlink;
    use std::sync::{Arc, Mutex};
    use tempfile::tempdir;

    #[derive(Default)]
    struct CandidateMockAdapter {
        sessions: Mutex<Vec<Value>>,
    }

    impl RuntimeAdapterPort for CandidateMockAdapter {
        fn list_models<'a>(
            &'a self,
            runtime: &'a str,
            session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_models(runtime, session_id)
        }

        fn list_sessions<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let items = self.sessions.lock().unwrap().clone();
            Box::pin(async move { Ok(Value::Array(items)) })
        }

        fn find_session<'a>(
            &'a self,
            session_id: &'a str,
            _runtime: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
            let items = self.sessions.lock().unwrap().clone();
            let sid = session_id.to_string();
            Box::pin(async move {
                Ok(items.into_iter().find(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id.eq_ignore_ascii_case(&sid))
                }))
            })
        }

        fn create_session<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
            model: Option<&'a str>,
            effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
        }

        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.resume_session(session_id, cwd)
        }

        fn interrupt_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.interrupt_session(session_id)
        }

        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.close_session(session_id)
        }

        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            model: Option<&'a str>,
            reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
        }

        fn list_member_mcp<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_member_mcp(session_id)
        }

        fn list_channel_skills<'a>(
            &'a self,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_channel_skills(cwd)
        }

        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            NoopRuntimeAdapterPort.apply_codex_proxy()
        }
    }

    let dir = tempdir().unwrap();
    let real_ws = dir.path().join("real-workspace");
    let link_ws = dir.path().join("link-workspace");
    let other_ws = dir.path().join("other-workspace");
    std::fs::create_dir_all(&real_ws).unwrap();
    std::fs::create_dir_all(&other_ws).unwrap();
    symlink(&real_ws, &link_ws).unwrap();

    let canonical_ws = std::fs::canonicalize(&real_ws)
        .unwrap()
        .to_string_lossy()
        .to_string();
    let link_ws_str = link_ws.to_string_lossy().to_string();
    let other_ws_str = std::fs::canonicalize(&other_ws)
        .unwrap()
        .to_string_lossy()
        .to_string();
    assert_ne!(
        normalize_workspace_identity(&link_ws_str),
        normalize_workspace_identity(&canonical_ws),
        "test requires distinct lexical paths pointing to the same canonical directory"
    );

    let db = dir.path().join("symlink_match.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r_link".into(),
            name: "symlink-room".into(),
            workspace_path: link_ws_str.clone(),
            raw_workspace_path: link_ws_str.clone(),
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
            id: "c_link".into(),
            room_id: "r_link".into(),
            name: "default".into(),
            description: String::new(),
            working_path: link_ws_str.clone(),
            is_default: true,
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

    // Also seed a second room using the canonical path to exercise `add_member`'s
    // stored_global fallback path when the session is absent from runtime candidates.
    storage
        .insert_room(&Room {
            id: "r_canon".into(),
            name: "canonical-room".into(),
            workspace_path: canonical_ws.clone(),
            raw_workspace_path: canonical_ws.clone(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    storage
        .upsert_session(
            "r_canon",
            &Session {
                id: "33333333-3333-4333-8333-333333333333".into(),
                name: "Stored Canonical Session".into(),
                provider: "openai".into(),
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

    let adapter = Arc::new(CandidateMockAdapter::default());
    adapter.sessions.lock().unwrap().extend([
        json!({
            "id": "11111111-1111-4111-8111-111111111111",
            "provider": "openai",
            "runtime": "codex",
            "name": "Canonical Add Session",
            "status": "idle",
            "archived": false,
            "model": "gpt-5.4",
            "cwd": canonical_ws,
        }),
        json!({
            "id": "22222222-2222-4222-8222-222222222222",
            "provider": "openai",
            "runtime": "codex",
            "name": "Canonical Bind Session",
            "status": "idle",
            "archived": false,
            "model": "gpt-5.4",
            "cwd": canonical_ws,
        }),
        json!({
            "id": "44444444-4444-4444-8444-444444444444",
            "provider": "openai",
            "runtime": "codex",
            "name": "Different Dir Session",
            "status": "idle",
            "archived": false,
            "model": "gpt-5.4",
            "cwd": other_ws_str,
        }),
    ]);

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage,
    )
    .unwrap()
    .with_runtime_adapter(adapter);
    let app = crate::build_app(state);

    // 1. Candidate listing keeps symlink-equivalent canonical sessions and filters out true mismatches.
    let (st, candidates) = json_req(
        &app,
        "GET",
        "/api/channel/c_link/session?runtime=codex",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let cand_ids: Vec<&str> = candidates
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.get("id").and_then(Value::as_str))
        .collect();
    assert!(cand_ids.contains(&"11111111-1111-4111-8111-111111111111"));
    assert!(cand_ids.contains(&"22222222-2222-4222-8222-222222222222"));
    assert!(!cand_ids.contains(&"44444444-4444-4444-8444-444444444444"));

    // 2. add_member(existing) with runtime candidate canonical cwd -> 201 Created.
    let (st, added) = json_req(
        &app,
        "POST",
        "/api/channel/c_link/member/add",
        Some(json!({
            "name": "SymlinkAddBot",
            "session": {
                "kind": "existing",
                "id": "11111111-1111-4111-8111-111111111111",
                "runtime": "codex"
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "unexpected response: {added}");
    assert_eq!(added["sessionId"], "11111111-1111-4111-8111-111111111111");

    // 3. DB-only session absent from runtime MUST NOT silently fall back -> 503 session_metadata_unavailable.
    let (st, added_stored) = json_req(
        &app,
        "POST",
        "/api/channel/c_link/member/add",
        Some(json!({
            "name": "SymlinkStoredBot",
            "session": {
                "kind": "existing",
                "id": "33333333-3333-4333-8333-333333333333",
                "runtime": "codex"
            }
        })),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::SERVICE_UNAVAILABLE,
        "unexpected response: {added_stored}"
    );
    assert_eq!(added_stored["code"], "session_metadata_unavailable");

    // 4. bind_member with runtime candidate canonical cwd -> 201 Created.
    let (st, created_member) = json_req(
        &app,
        "POST",
        "/api/channel/c_link/member",
        Some(json!({ "name": "SymlinkBindBot" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let bind_mid = created_member["id"].as_str().unwrap().to_string();
    let (st, bound) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c_link/member/{bind_mid}/bind"),
        Some(json!({
            "sessionId": "22222222-2222-4222-8222-222222222222",
            "runtime": "codex"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "unexpected response: {bound}");
    assert_eq!(bound["sessionId"], "22222222-2222-4222-8222-222222222222");

    // 5. Truly different directory STILL strictly returns 409 session_directory_mismatch
    //    for both add_member(existing) and bind_member.
    let (st, err_add) = json_req(
        &app,
        "POST",
        "/api/channel/c_link/member/add",
        Some(json!({
            "name": "OtherDirAddBot",
            "session": {
                "kind": "existing",
                "id": "44444444-4444-4444-8444-444444444444",
                "runtime": "codex"
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err_add["code"], "session_directory_mismatch");

    let (st, other_member) = json_req(
        &app,
        "POST",
        "/api/channel/c_link/member",
        Some(json!({ "name": "OtherDirBindBot" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let other_mid = other_member["id"].as_str().unwrap().to_string();
    let (st, err_bind) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c_link/member/{other_mid}/bind"),
        Some(json!({
            "sessionId": "44444444-4444-4444-8444-444444444444",
            "runtime": "codex"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err_bind["code"], "session_directory_mismatch");
}

#[tokio::test]
async fn get_session_hits_unbound_runtime_falls_back_to_db_and_validates_runtime_query() {
    use crate::ports::{BoxFuture, RuntimeAdapterPort};
    use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct LookupMockAdapter {
        sessions: Mutex<Vec<Value>>,
    }

    impl RuntimeAdapterPort for LookupMockAdapter {
        fn list_models<'a>(
            &'a self,
            _runtime: &'a str,
            _session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }
        fn list_session_models<'a>(
            &'a self,
            _runtime: &'a str,
            _include_all: bool,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }
        fn list_sessions<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }
        fn find_session<'a>(
            &'a self,
            session_id: &'a str,
            runtime: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
            let rows = self.sessions.lock().unwrap().clone();
            let target_id = session_id.to_string();
            let target_rt = runtime.map(ToOwned::to_owned);
            Box::pin(async move {
                let found = rows.into_iter().find(|row| {
                    let id_ok = row
                        .get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id.eq_ignore_ascii_case(&target_id));
                    if !id_ok {
                        return false;
                    }
                    match target_rt.as_deref() {
                        Some(rt) => row
                            .get("runtime")
                            .and_then(Value::as_str)
                            .unwrap_or("codex")
                            .eq_ignore_ascii_case(rt),
                        None => true,
                    }
                });
                Ok(found)
            })
        }
        fn create_session<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
            _model: Option<&'a str>,
            _effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn resume_session<'a>(
            &'a self,
            _session_id: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn interrupt_session<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn close_session<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn update_session_model<'a>(
            &'a self,
            _session_id: &'a str,
            _model: Option<&'a str>,
            _effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn list_member_mcp<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }
        fn list_channel_skills<'a>(
            &'a self,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }
        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            Box::pin(async { Ok(()) })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("get_session.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();
    let ws = dir.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let ws_str = ws.to_string_lossy().to_string();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room1".into(),
            workspace_path: ws_str.clone(),
            raw_workspace_path: ws_str.clone(),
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
            id: "c1".into(),
            room_id: "r1".into(),
            name: "default".into(),
            description: String::new(),
            working_path: ws_str.clone(),
            is_default: true,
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

    let db_only_sid = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    storage
        .upsert_session(
            "r1",
            &Session {
                id: db_only_sid.into(),
                name: "Stored Antigravity".into(),
                provider: "antigravity".into(),
                runtime: "antigravity".into(),
                model: Some("gemini-3-pro".into()),
                reasoning_effort: None,
                presence: Presence::Offline,
                observed_at: Some(now),
                can_rename: false,
            },
        )
        .await
        .unwrap();

    let live_unbound_sid = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    let adapter = Arc::new(LookupMockAdapter::default());
    adapter.sessions.lock().unwrap().push(json!({
        "id": live_unbound_sid,
        "provider": "openai",
        "runtime": "codex",
        "name": "Fresh Unbound Codex",
        "status": "idle",
        "archived": false,
        "model": "gpt-5.4",
        "reasoningEffort": "high",
        "cwd": ws_str,
        "updatedAt": "2026-12-29T12:00:00Z",
    }));

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage,
    )
    .unwrap()
    .with_runtime_adapter(adapter);
    let app = crate::build_app(state);

    // 1. Live unbound session not in DB -> 200 OK with full SessionSnapshot fields.
    let (st, snap) = json_req(
        &app,
        "GET",
        &format!("/api/session/{live_unbound_sid}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "unexpected response: {snap}");
    assert_eq!(snap["id"], live_unbound_sid);
    assert_eq!(snap["provider"], "openai");
    assert_eq!(snap["runtime"], "codex");
    assert_eq!(snap["name"], "Fresh Unbound Codex");
    assert_eq!(snap["status"], "idle");
    assert_eq!(snap["archived"], false);
    assert_eq!(snap["model"], "gpt-5.4");
    assert_eq!(snap["reasoningEffort"], "high");
    assert_eq!(snap["cwd"], ws_str);
    assert_eq!(snap["presence"], "available");
    assert_eq!(snap["observedAt"], "2026-12-29T12:00:00Z");
    assert_eq!(snap["usable"], true);
    assert_eq!(snap["canRename"], true);

    // 2. Explicit matching ?runtime=codex -> 200 OK; mismatched ?runtime=claude -> 404.
    let (st, snap_rt) = json_req(
        &app,
        "GET",
        &format!("/api/session/{live_unbound_sid}?runtime=codex"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(snap_rt["id"], live_unbound_sid);

    let (st, err_mismatch) = json_req(
        &app,
        "GET",
        &format!("/api/session/{live_unbound_sid}?runtime=claude"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(err_mismatch["code"], "session_not_found");

    // 3. Invalid ?runtime=bogus and empty ?runtime= -> 422 validation_error.
    let (st, err_bogus) = json_req(
        &app,
        "GET",
        &format!("/api/session/{live_unbound_sid}?runtime=bogus"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err_bogus["code"], "validation_error");

    let (st, err_blank) = json_req(
        &app,
        "GET",
        &format!("/api/session/{live_unbound_sid}?runtime="),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err_blank["code"], "validation_error");

    // 4. DB fallback when runtime returns Ok(None), respecting ?runtime= filter.
    let (st, db_snap) = json_req(&app, "GET", &format!("/api/session/{db_only_sid}"), None).await;
    assert_eq!(st, StatusCode::OK, "unexpected response: {db_snap}");
    assert_eq!(db_snap["id"], db_only_sid);
    assert_eq!(db_snap["runtime"], "antigravity");
    assert_eq!(db_snap["status"], "offline");
    assert_eq!(db_snap["presence"], "offline");
    assert_eq!(db_snap["usable"], true);
    assert_eq!(db_snap["canRename"], false);
    assert!(!db_snap["observedAt"].is_null());

    let (st, db_rt_mismatch) = json_req(
        &app,
        "GET",
        &format!("/api/session/{db_only_sid}?runtime=codex"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(db_rt_mismatch["code"], "session_not_found");

    // 5. Missing session -> 404 session_not_found.
    let (st, err_missing) = json_req(
        &app,
        "GET",
        "/api/session/cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(err_missing["code"], "session_not_found");
}

#[tokio::test]
async fn member_and_group_dtos_reject_unknown_fields_with_422() {
    use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("dto_strict.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();
    let ws = dir.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let ws_str = ws.to_string_lossy().to_string();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room1".into(),
            workspace_path: ws_str.clone(),
            raw_workspace_path: ws_str.clone(),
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
            id: "c1".into(),
            room_id: "r1".into(),
            name: "default".into(),
            description: String::new(),
            working_path: ws_str.clone(),
            is_default: true,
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

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage,
    )
    .unwrap();
    let app = crate::build_app(state);

    // Seed one valid group & member for PATCH / bind / context checks.
    let (st, group) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/group",
        Some(json!({ "name": "Alpha" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let gid = group["id"].as_str().unwrap().to_string();

    let (st, member) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member",
        Some(json!({ "name": "StrictBot" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let mid = member["id"].as_str().unwrap().to_string();

    // 1. UpdateGroupBody rejects unknown field `parentId` with 422 validation_error.
    let (st, err) = json_req(
        &app,
        "PATCH",
        &format!("/api/channel/c1/member/group/{gid}"),
        Some(json!({ "parentId": gid })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    // 2. CreateGroupBody rejects unknown field.
    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member/group",
        Some(json!({ "name": "Beta", "parentId": gid })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    // 3. CreateMemberBody rejects unknown field.
    let (st, err) = json_req(
        &app,
        "POST",
        "/api/channel/c1/member",
        Some(json!({ "name": "OtherBot", "unknownField": 123 })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    // 4. BindMemberBody rejects unknown field.
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c1/member/{mid}/bind"),
        Some(json!({ "sessionId": "11111111-1111-4111-8111-111111111111", "extra": true })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    // 5. ContextBody rejects unknown field.
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/c1/member/{mid}/context"),
        Some(json!({ "limit": 10, "unknownCursor": 1 })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    // 6. CreateSessionBody rejects unknown field.
    let (st, err) = json_req(
        &app,
        "POST",
        "/api/session",
        Some(json!({ "cwd": ws_str, "model": "gpt-5.4", "unknownFlag": true })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");
}

#[tokio::test]
async fn wave2_members_groups_catalog_context_and_bind_contracts() {
    use conflua_domain::models::{Channel, ChannelStatus, Message, Room, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};

    #[derive(Default)]
    struct InspectMockAdapter {
        sessions: Mutex<HashMap<String, Result<Option<Value>, DomainError>>>,
        create_without_id: Mutex<bool>,
    }

    impl RuntimeAdapterPort for InspectMockAdapter {
        fn list_models<'a>(
            &'a self,
            runtime: &'a str,
            session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_models(runtime, session_id)
        }

        fn list_sessions<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }

        fn find_session<'a>(
            &'a self,
            session_id: &'a str,
            _runtime: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
            let outcome = self
                .sessions
                .lock()
                .unwrap()
                .get(session_id)
                .cloned()
                .unwrap_or(Ok(None));
            Box::pin(async move { outcome })
        }

        fn create_session<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
            _model: Option<&'a str>,
            _effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let omit_id = *self.create_without_id.lock().unwrap();
            Box::pin(async move {
                if omit_id {
                    Ok(json!({ "status": "idle" }))
                } else {
                    Ok(json!({
                        "id": "99999999-9999-4999-8999-999999999999",
                        "runtime": "codex",
                        "provider": "openai",
                        "name": "Created",
                        "status": "idle",
                    }))
                }
            })
        }

        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.resume_session(session_id, cwd)
        }

        fn interrupt_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.interrupt_session(session_id)
        }

        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.close_session(session_id)
        }

        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            model: Option<&'a str>,
            reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
        }

        fn list_member_mcp<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_member_mcp(session_id)
        }

        fn list_channel_skills<'a>(
            &'a self,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_channel_skills(cwd)
        }

        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            NoopRuntimeAdapterPort.apply_codex_proxy()
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("wave2_members.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();
    let ws = dir.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let ws_str = ws.to_string_lossy().to_string();

    let room_id = "0SF3S536W02SH";
    let c1_id = "0SF3S536W02S1";
    let c2_id = "0SF3S536W02S2";
    let c_arch_id = "0SF3S536W02S3";

    storage
        .insert_room(&Room {
            id: room_id.into(),
            name: "Wave2Room".into(),
            workspace_path: ws_str.clone(),
            raw_workspace_path: ws_str.clone(),
            description: "room desc".into(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    for (cid, name, is_def, status) in [
        (c1_id, "default", true, ChannelStatus::Active),
        (c2_id, "dev", false, ChannelStatus::Active),
        (c_arch_id, "arch", false, ChannelStatus::Archived),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: room_id.into(),
                name: name.into(),
                description: String::new(),
                working_path: ws_str.clone(),
                is_default: is_def,
                status,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: (status == ChannelStatus::Archived).then_some(now),
            })
            .await
            .unwrap();
    }

    storage
        .insert_member(
            room_id,
            c1_id,
            &Member {
                id: "u1".into(),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "用户".into(),
                initials: "用".into(),
                presence: Presence::Available,
                activity: "online".into(),
                activity_source: "user".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let sid_valid = "11111111-1111-4111-8111-111111111111";
    let sid_archived = "22222222-2222-4222-8222-222222222222";
    let sid_error = "33333333-3333-4333-8333-333333333333";
    let sid_unconn = "44444444-4444-4444-8444-444444444444";
    let sid_no_cwd = "55555555-5555-4555-8555-555555555555";
    let sid_wrong_id = "66666666-6666-4666-8666-666666666666";
    let sid_down = "77777777-7777-4777-8777-777777777777";
    let sid_c2_only = "88888888-8888-4888-8888-888888888888";

    let adapter = Arc::new(InspectMockAdapter::default());
    {
        let mut map = adapter.sessions.lock().unwrap();
        map.insert(
            sid_valid.into(),
            Ok(Some(json!({
                "id": sid_valid,
                "provider": "openai",
                "runtime": "codex",
                "name": "Valid",
                "status": "idle",
                "archived": false,
                "model": "gpt-5.4",
                "cwd": ws_str,
            }))),
        );
        map.insert(
            sid_archived.into(),
            Ok(Some(json!({
                "id": sid_archived,
                "runtime": "codex",
                "status": "idle",
                "archived": true,
                "cwd": ws_str,
            }))),
        );
        map.insert(
            sid_error.into(),
            Ok(Some(json!({
                "id": sid_error,
                "runtime": "codex",
                "status": "error",
                "archived": false,
                "cwd": ws_str,
            }))),
        );
        map.insert(
            sid_unconn.into(),
            Ok(Some(json!({
                "id": sid_unconn,
                "runtime": "codex",
                "status": "unavailable",
                "archived": false,
                "cwd": ws_str,
            }))),
        );
        map.insert(
            sid_no_cwd.into(),
            Ok(Some(json!({
                "id": sid_no_cwd,
                "runtime": "codex",
                "status": "idle",
                "archived": false,
            }))),
        );
        map.insert(
            sid_wrong_id.into(),
            Ok(Some(json!({
                "id": sid_valid,
                "runtime": "codex",
                "status": "idle",
                "archived": false,
                "cwd": ws_str,
            }))),
        );
        map.insert(
            sid_down.into(),
            Err(DomainError::unavailable("codex_daemon_unavailable", "down")),
        );
        map.insert(
            sid_c2_only.into(),
            Ok(Some(json!({
                "id": sid_c2_only,
                "runtime": "codex",
                "status": "idle",
                "archived": false,
                "cwd": ws_str,
            }))),
        );
    }

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(adapter.clone());
    let app = crate::build_app(state.clone());

    // 1. Group projection (MemberGroupNode), snake_case alias, name: null -> 422, parentGroupId: "" -> 422, DELETE invalid bool -> 422
    let (st, g_z) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/group"),
        Some(json!({ "name": "Zeta" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(g_z.as_object().unwrap().len(), 3);
    assert!(g_z.get("roomId").is_none());
    let gz_id = g_z["id"].as_str().unwrap().to_string();

    let (st, g_a) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/group"),
        Some(json!({ "name": "Alpha", "parent_group_id": gz_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(g_a["parentGroupId"], gz_id);
    let ga_id = g_a["id"].as_str().unwrap().to_string();

    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/group"),
        Some(json!({ "name": "BadParent", "parentGroupId": "" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    let (st, err) = json_req(
        &app,
        "PATCH",
        &format!("/api/channel/{c1_id}/member/group/{ga_id}"),
        Some(json!({ "name": null })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    let (st, err) = json_req(
        &app,
        "DELETE",
        &format!("/api/channel/{c1_id}/member/group/{ga_id}?confirm_contents=notabool"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    // 2. GET /member/tree sorted by (name, id) + MemberGroupNode projection
    let (st, m_z) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member"),
        Some(json!({ "name": " \tZed\n", "group_id": ga_id })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(m_z["name"], "Zed");
    assert_eq!(m_z["activitySource"], "unknown");
    assert!(m_z.as_object().unwrap().contains_key("channelId"));
    assert!(m_z["channelId"].is_null());
    let mz_id = m_z["id"].as_str().unwrap().to_string();

    let (st, m_a) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member"),
        Some(json!({ "name": "Amy" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ma_id = m_a["id"].as_str().unwrap().to_string();

    let (st, tree) = json_req(
        &app,
        "GET",
        &format!("/api/channel/{c1_id}/member/tree"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let g_names: Vec<&str> = tree["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            assert_eq!(g.as_object().unwrap().len(), 3);
            g["name"].as_str().unwrap()
        })
        .collect();
    assert_eq!(g_names, vec!["Alpha", "Zeta"]);
    let m_names: Vec<&str> = tree["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(m_names, vec!["Amy", "Zed", "用户"]);

    // 3. POST /bind & POST /member/add strict inspect & UUID checks + BindMemberBody extra forbid
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/{ma_id}/bind"),
        Some(json!({ "sessionId": sid_valid, "provider": "openai" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/{ma_id}/bind"),
        Some(json!({ "sessionId": "not-a-uuid" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "session_id_invalid");

    for (bad_sid, expected_st, expected_code) in [
        (sid_archived, StatusCode::CONFLICT, "session_archived"),
        (sid_error, StatusCode::CONFLICT, "session_error"),
        (sid_unconn, StatusCode::CONFLICT, "session_not_connected"),
        (
            sid_no_cwd,
            StatusCode::CONFLICT,
            "session_directory_mismatch",
        ),
        (
            sid_wrong_id,
            StatusCode::CONFLICT,
            "session_identity_mismatch",
        ),
        (
            sid_down,
            StatusCode::SERVICE_UNAVAILABLE,
            "session_metadata_unavailable",
        ),
        (
            "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            StatusCode::SERVICE_UNAVAILABLE,
            "session_metadata_unavailable",
        ),
    ] {
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{ma_id}/bind"),
            Some(json!({ "session_id": bad_sid })),
        )
        .await;
        assert_eq!(st, expected_st, "sid={bad_sid} err={err}");
        assert_eq!(err["code"], expected_code, "sid={bad_sid} err={err}");
    }

    // Bind valid session to Amy in c1 and also add it in c2 & c_arch to verify metadata scoping & cross-channel session events
    let (st, bound_amy) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/{ma_id}/bind"),
        Some(json!({ "session_id": sid_valid })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert!(bound_amy.as_object().unwrap().contains_key("channelId"));
    assert!(bound_amy["channelId"].is_null());

    // Add sid_c2_only in c2 so we verify c1 metadata does NOT include c2-only session
    let (st, _) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c2_id}/member/add"),
        Some(json!({
            "name": "C2Only",
            "session": { "kind": "existing", "id": sid_c2_only, "runtime": "codex" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    // Also seed an archived-channel binding to sid_valid; metadata joinedChannels MUST exclude c_arch
    storage
        .insert_member(
            room_id,
            c_arch_id,
            &Member {
                id: "m-arch-1".into(),
                kind: MemberKind::Agent,
                session_id: Some(sid_valid.into()),
                group_id: None,
                name: "ArchPeer".into(),
                initials: "AP".into(),
                presence: Presence::Offline,
                activity: "offline".into(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let c1_events_before = storage
        .list_room_events_after(room_id, c1_id, 0, 100)
        .await
        .unwrap()
        .len();
    let (st, c2_shared) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c2_id}/member/add"),
        Some(json!({
            "name": "C2Shared",
            "session": { "kind": "existing", "id": sid_valid, "runtime": "codex" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    // Cross-channel 'session' event must have been appended to c1!
    let c1_events_after = storage
        .list_room_events_after(room_id, c1_id, 0, 100)
        .await
        .unwrap();
    assert!(c1_events_after.len() > c1_events_before);
    assert!(c1_events_after
        .iter()
        .skip(c1_events_before)
        .any(|ev| ev.kind == "session" && ev.entity_id == sid_valid));

    // Verify c2_shared.metadata.sessions excludes c_arch from joinedChannels!
    let c2_sessions = c2_shared["metadata"]["sessions"].as_array().unwrap();
    let shared_sess_meta = c2_sessions.iter().find(|s| s["id"] == sid_valid).unwrap();
    let joined_ids: Vec<&str> = shared_sess_meta["joinedChannels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(joined_ids, vec![c1_id, c2_id]);

    // 4. POST /member/add(new) without returned id -> 503 session_create_unknown with outcome/sessionId/recovery
    *adapter.create_without_id.lock().unwrap() = true;
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/add"),
        Some(json!({
            "name": "NoIdBot",
            "session": { "kind": "new", "model": "gpt-5.4" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(err["code"], "session_create_unknown");
    assert_eq!(err["outcome"], "unknown");
    assert!(err.as_object().unwrap().contains_key("sessionId"));
    assert!(err["sessionId"].is_null());
    assert_eq!(err["recovery"], "list_sessions");

    // 5. POST /member/{id}/remove with closeSession: false MUST serialize "sessionClose": null and "channelId": null
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/{mz_id}/remove"),
        Some(json!({ "closeSession": false, "expectedSessionId": "bad-uuid" })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "session_id_invalid");

    let (st, rem_unbound) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/{mz_id}/remove"),
        Some(json!({ "close_session": false })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(rem_unbound
        .as_object()
        .unwrap()
        .contains_key("sessionClose"));
    assert!(rem_unbound["sessionClose"].is_null());
    assert!(rem_unbound.as_object().unwrap().contains_key("channelId"));
    assert!(rem_unbound["channelId"].is_null());

    // Also check c1 metadata now only includes sid_valid (NOT sid_c2_only!)
    let c1_sess_ids: Vec<&str> = rem_unbound["metadata"]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(c1_sess_ids, vec![sid_valid]);

    // 6. GET /member/{id}/catalog exact schema + X-Conflua-Session-Id caller check
    let req_bad_caller = Request::builder()
        .method("GET")
        .uri(format!("/api/channel/{c1_id}/member/{ma_id}/catalog"))
        .header("x-conflua-session-id", sid_c2_only)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req_bad_caller).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let err: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(err["code"], "session_not_joined");

    let req_ok_caller = Request::builder()
        .method("GET")
        .uri(format!("/api/channel/{c1_id}/member/{ma_id}/catalog"))
        .header("x-conflua-session-id", sid_valid)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req_ok_caller).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let cat: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(cat["channelId"], c1_id);
    assert_eq!(cat["workingPath"], ws_str);
    assert_eq!(cat["roomId"], room_id);
    assert_eq!(cat["roomName"], "Wave2Room");
    assert_eq!(cat["roomDescription"], "room desc");
    assert_eq!(cat["workspacePath"], ws_str);
    assert_eq!(cat["memberId"], ma_id);
    assert!(cat.get("channelName").is_none());
    assert!(cat.get("memberName").is_none());
    for m in cat["members"].as_array().unwrap() {
        assert_eq!(m.as_object().unwrap().len(), 4);
        assert!(m.get("sessionId").is_none());
    }

    // 7. POST /member/{id}/context: visibility, forward pagination, ContextMessage projection,
    //    validation, archived guard, image projection, and conditional audit queryId
    let (st, m_other) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member"),
        Some(json!({ "name": "OtherBot" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let other_id = m_other["id"].as_str().unwrap().to_string();

    // Store a valid 1x1 PNG to test X-Conflua-Image-Paths: local
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xFC,
        0xCF, 0xC0, 0x50, 0x0F, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xA9, 0x8C, 0x21, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let img = state
        .images
        .for_channel(c1_id)
        .unwrap()
        .save(room_id, png_1x1)
        .unwrap();
    let img_url = format!("/api/channel/{c1_id}/image/{}", img.id);

    for (seq, id, sender_id, recipient_id, content) in [
        (
            1,
            "msg-1",
            "u1",
            ma_id.as_str(),
            format!("hi ![p]({img_url})"),
        ),
        (
            2,
            "msg-2",
            "u1",
            other_id.as_str(),
            "secret for other".to_string(),
        ),
        (3, "msg-3", ma_id.as_str(), "u1", "reply 3".to_string()),
        (4, "msg-4", "u1", ma_id.as_str(), "followup 4".to_string()),
    ] {
        storage
            .insert_message(
                room_id,
                c1_id,
                &Message {
                    id: id.into(),
                    publication_id: Some(format!("pub-{seq}")),
                    seq,
                    sender_id: sender_id.into(),
                    sender_name: "Sender".into(),
                    sender_channel_id: None,
                    sender_channel_name: None,
                    content,
                    capabilities: vec![],
                    mentioned_member_ids: vec![recipient_id.into()],
                    mentioned_group_ids: vec![],
                    group_mentions: vec![],
                    recipient_ids: vec![recipient_id.into()],
                    reply_to_message_id: None,
                    created_at: now,
                    deliveries: vec![],
                    message_kind: conflua_domain::models::MessageKind::Chat,
                    direct_meta: None,
                },
            )
            .await
            .unwrap();
    }

    // Single-message query to invisible message -> 404 message_not_visible (no privilege escalation!)
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/{ma_id}/context"),
        Some(json!({ "messageSeq": 2 })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(err["code"], "message_not_visible");

    // Mutual exclusivity & bounds -> 422 validation_error
    for bad_body in [
        json!({ "messageId": "msg-1", "messageSeq": 1 }),
        json!({ "messageId": "msg-1", "keyword": "hi" }),
        json!({ "beforeSeq": 4, "afterSeq": 0 }),
        json!({ "limit": 0 }),
        json!({ "limit": 201 }),
        json!({ "keyword": "   " }),
    ] {
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{ma_id}/context"),
            Some(bad_body),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");
    }

    // Archived channel -> 409 channel_archived
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c_arch_id}/member/m-arch-1/context"),
        Some(json!({ "limit": 10 })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(err["code"], "channel_archived");

    // Missing member -> 404 member_not_found
    let (st, err) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/no-such-member/context"),
        Some(json!({ "limit": 10 })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(err["code"], "member_not_found");

    // Forward pagination (afterSeq=0, limit=2) returns earliest 2 visible messages [seq 1, seq 3] + nextAfterSeq=3 + local image path
    let req_ctx = Request::builder()
        .method("POST")
        .uri(format!("/api/channel/{c1_id}/member/{ma_id}/context"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-conflua-session-id", sid_valid)
        .header("x-conflua-image-paths", "local")
        .body(Body::from(
            json!({ "after_seq": 0, "limit": 2 }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req_ctx).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let ctx: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(ctx["queryId"].as_str().is_some());
    assert_eq!(ctx["hasMore"], true);
    assert!(ctx["nextBeforeSeq"].is_null());
    assert_eq!(ctx["nextAfterSeq"], 3);
    assert!(ctx.get("memberId").is_none());
    let msgs = ctx["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0]["seq"], 1);
    assert_eq!(msgs[1]["seq"], 3);
    assert!(msgs[0]["content"]
        .as_str()
        .unwrap()
        .contains(&img.path.replace('\\', "/")));
    // ContextMessage projection must omit publicationId, recipientIds, deliveries
    assert!(msgs[0].get("publicationId").is_none());
    assert!(msgs[0].get("recipientIds").is_none());
    assert!(msgs[0].get("deliveries").is_none());

    // Empty result -> queryId is null, hasMore is false
    let (st, empty_ctx) = json_req(
        &app,
        "POST",
        &format!("/api/channel/{c1_id}/member/{ma_id}/context"),
        Some(json!({ "keyword": "nonexistent-needle" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(empty_ctx["queryId"].is_null());
    assert_eq!(empty_ctx["hasMore"], false);
    assert_eq!(empty_ctx["messages"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn member_and_group_removal_use_fast_path_while_explicit_close_keeps_contract() {
    #[derive(Default)]
    struct RemovalVsExplicitAdapter {
        removal_closed: Mutex<Vec<String>>,
        explicit_closed: Mutex<Vec<String>>,
    }

    impl RuntimeAdapterPort for RemovalVsExplicitAdapter {
        fn list_models<'a>(
            &'a self,
            runtime: &'a str,
            session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_models(runtime, session_id)
        }

        fn list_sessions<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_sessions(runtime, cwd)
        }

        fn create_session<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
            model: Option<&'a str>,
            effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
        }

        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.resume_session(session_id, cwd)
        }

        fn interrupt_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.interrupt_session(session_id)
        }

        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            self.explicit_closed.lock().unwrap().push(sid.clone());
            Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
        }

        fn close_session_on_removal<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            self.removal_closed.lock().unwrap().push(sid.clone());
            Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
        }

        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            model: Option<&'a str>,
            reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
        }

        fn list_member_mcp<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_member_mcp(session_id)
        }

        fn list_channel_skills<'a>(
            &'a self,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_channel_skills(cwd)
        }

        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            NoopRuntimeAdapterPort.apply_codex_proxy()
        }
    }

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("members-fast-close.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let adapter = Arc::new(RemovalVsExplicitAdapter::default());
    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(adapter.clone());
    let app = crate::build_app(state);
    let now = Utc::now();

    let room_id = "r_mem_fast";
    let ch_id = "c_mem_fast";
    let grp_id = "g_mem_fast";
    storage
        .insert_room(&Room {
            id: room_id.into(),
            name: "Fast Member Room".into(),
            workspace_path: dir.path().to_string_lossy().to_string(),
            raw_workspace_path: dir.path().to_string_lossy().to_string(),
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
            name: "general".into(),
            description: String::new(),
            working_path: dir.path().to_string_lossy().to_string(),
            is_default: true,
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
        .insert_member_group(&MemberGroup {
            id: grp_id.into(),
            room_id: room_id.into(),
            channel_id: ch_id.into(),
            name: "Workers".into(),
            parent_group_id: None,
            deleted_at: None,
        })
        .await
        .unwrap();

    let sid_grp = "01960000-0000-7000-8000-0000000000e1";
    let sid_rm = "01960000-0000-7000-8000-0000000000e2";
    let sid_exp = "01960000-0000-7000-8000-0000000000e3";

    for (mid, sid, gid) in [
        ("m_grp", sid_grp, Some(grp_id)),
        ("m_rm", sid_rm, None),
        ("m_exp", sid_exp, None),
    ] {
        storage
            .upsert_session(
                room_id,
                &Session {
                    id: sid.into(),
                    name: mid.into(),
                    provider: "antigravity".into(),
                    runtime: "antigravity".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Offline,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                room_id,
                ch_id,
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some(sid.into()),
                    group_id: gid.map(ToOwned::to_owned),
                    name: mid.into(),
                    initials: "A".into(),
                    presence: Presence::Offline,
                    activity: String::new(),
                    activity_source: "antigravity".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    // 1. Removing a member uses close_session_on_removal.
    let rm_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{ch_id}/member/m_rm/remove"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "closeSession": true }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rm_resp.status(), StatusCode::OK);
    assert_eq!(
        adapter.removal_closed.lock().unwrap().as_slice(),
        &[sid_rm.to_string()]
    );
    assert!(adapter.explicit_closed.lock().unwrap().is_empty());

    // 2. Deleting a member group uses close_session_on_removal.
    let grp_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/channel/{ch_id}/member/group/{grp_id}?confirmContents=true&closeSession=true"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(grp_resp.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        adapter.removal_closed.lock().unwrap().as_slice(),
        &[sid_rm.to_string(), sid_grp.to_string()]
    );
    assert!(adapter.explicit_closed.lock().unwrap().is_empty());

    // 3. Explicit member close-session endpoint still calls close_session.
    let member_close = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{ch_id}/member/m_exp/close-session"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(member_close.status(), StatusCode::OK);
    assert_eq!(
        adapter.explicit_closed.lock().unwrap().as_slice(),
        &[sid_exp.to_string()]
    );
    assert_eq!(adapter.removal_closed.lock().unwrap().len(), 2);

    // 4. Unbind/remove member without closing, then explicit POST /api/session/{id}/close calls close_session.
    let rm_no_close = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{ch_id}/member/m_exp/remove"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "closeSession": false }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rm_no_close.status(), StatusCode::OK);

    let explicit_session_close = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/session/{sid_exp}/close"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(explicit_session_close.status(), StatusCode::OK);
    assert_eq!(
        adapter.explicit_closed.lock().unwrap().as_slice(),
        &[sid_exp.to_string(), sid_exp.to_string()]
    );
    assert_eq!(adapter.removal_closed.lock().unwrap().len(), 2);

    storage.pool().close().await;
}
