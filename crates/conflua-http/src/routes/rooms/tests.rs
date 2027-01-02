use crate::state::AppState;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    Channel, ChannelStatus, Member, MemberKind, Presence, Room, WorkspaceKind,
};
use serde_json::json;

use super::events_ws::{
    build_activity_fields, build_metadata_object, run_channel_event_stream_with_keepalive,
};
use axum::body::{to_bytes, Body};
use axum::http::Request;
use conflua_domain::models::{Message, Session};
use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
use serde_json::Value;
use tempfile::tempdir;
use tower::ServiceExt as _;

use crate::{build_app, AppConfig};

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn setup_app() -> (tempfile::TempDir, Storage, axum::Router) {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("http-read-cursors.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let state = AppState::new(cfg, storage.clone()).unwrap();
    let app = build_app(state);
    (dir, storage, app)
}

#[tokio::test]
async fn message_heads_and_read_cursors_http_contract_end_to_end() {
    let (dir, storage, app) = setup_app().await;
    let now = Utc::now();

    let room_id = "r_http_1".to_string();
    let ch_a = "c_http_a".to_string();
    let ch_b = "c_http_b".to_string();
    let ch_c = "c_http_c".to_string();
    let ch_archived = "c_http_archived".to_string();

    storage
        .insert_room(&Room {
            id: room_id.clone(),
            name: "HTTP Room".into(),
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

    for (cid, name, is_default, status) in [
        (&ch_a, "默认", true, ChannelStatus::Active),
        (&ch_b, "空频道", false, ChannelStatus::Active),
        (&ch_archived, "已归档", false, ChannelStatus::Archived),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.clone(),
                room_id: room_id.clone(),
                name: name.into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default,
                status,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: if status == ChannelStatus::Archived {
                    Some(now)
                } else {
                    None
                },
            })
            .await
            .unwrap();
    }

    storage
        .upsert_session(
            &room_id,
            &Session {
                id: "sess-a".into(),
                name: "后端".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: None,
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(now),
                can_rename: false,
            },
        )
        .await
        .unwrap();

    storage
        .insert_member(
            &room_id,
            &ch_a,
            &Member {
                id: "human-a".into(),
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
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_a,
            &Member {
                id: "agent-a".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-a".into()),
                group_id: None,
                name: "后端".into(),
                initials: "后".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: String::new(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let mk_msg = |id: &str, sender: &str| Message {
        id: id.into(),
        publication_id: None,
        seq: 0,
        sender_id: sender.into(),
        sender_name: sender.into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "hello".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    // Agent msg seq=1, Human msg seq=2 -> latestSeq must stay 1
    storage
        .publish_message_atomic(&room_id, &ch_a, &mut mk_msg("m1", "agent-a"))
        .await
        .unwrap();
    storage
        .publish_message_atomic(&room_id, &ch_a, &mut mk_msg("m2", "human-a"))
        .await
        .unwrap();

    let cursors_file = dir.path().join("read-cursors.json");
    assert!(!cursors_file.exists());

    // 1. First GET establishes baseline and returns real x-conflua-active-agents = "1"
    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/channel/message-heads")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        first
            .headers()
            .get("x-conflua-active-agents")
            .and_then(|v| v.to_str().ok()),
        Some("1")
    );
    let first_body = read_json(first).await;
    assert_eq!(
        first_body,
        json!([
            {"roomId": room_id, "channelId": ch_a, "latestSeq": 1, "seenSeq": 1},
            {"roomId": room_id, "channelId": ch_b, "latestSeq": 0, "seenSeq": 0},
        ])
    );
    assert!(cursors_file.is_file());
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(&cursors_file).unwrap()).unwrap();
    assert_eq!(
        saved,
        json!({
            "version": 1,
            "initialized": true,
            "channels": { room_id.clone(): { ch_a.clone(): 1 } }
        })
    );

    // 2. New agent message in ch_a + brand new channel ch_c with agent message
    storage
        .publish_message_atomic(&room_id, &ch_a, &mut mk_msg("m3", "agent-a"))
        .await
        .unwrap();
    storage
        .insert_channel(&Channel {
            id: ch_c.clone(),
            room_id: room_id.clone(),
            name: "新频道".into(),
            description: String::new(),
            working_path: dir.path().to_string_lossy().to_string(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(now + chrono::Duration::seconds(1)),
            archived_at: None,
        })
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_c,
            &Member {
                id: "agent-c".into(),
                kind: MemberKind::Agent,
                session_id: None,
                group_id: None,
                name: "前端".into(),
                initials: "前".into(),
                presence: Presence::Offline,
                activity: String::new(),
                activity_source: String::new(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .publish_message_atomic(&room_id, &ch_c, &mut mk_msg("mc1", "agent-c"))
        .await
        .unwrap();

    let second = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/channel/message-heads")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    assert_eq!(
        read_json(second).await,
        json!([
            {"roomId": room_id, "channelId": ch_a, "latestSeq": 3, "seenSeq": 1},
            {"roomId": room_id, "channelId": ch_b, "latestSeq": 0, "seenSeq": 0},
            {"roomId": room_id, "channelId": ch_c, "latestSeq": 1, "seenSeq": 0},
        ])
    );

    // 3. PATCH /api/channel/read-cursors merges monotonically and returns updated entries
    let patch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/channel/read-cursors")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "cursors": [
                            {"roomId": room_id, "channelId": ch_a, "seenSeq": 3},
                            {"room_id": room_id, "channel_id": ch_c, "seen_seq": 1},
                            {"roomId": room_id, "channelId": ch_a, "seenSeq": 2},
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), StatusCode::OK);
    assert_eq!(
        read_json(patch_resp).await,
        json!({
            "updated": [
                {"roomId": room_id, "channelId": ch_a, "seenSeq": 3},
                {"roomId": room_id, "channelId": ch_c, "seenSeq": 1},
            ]
        })
    );

    // Lower value does not regress
    let lower_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/channel/read-cursors")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": 1}]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(lower_resp.status(), StatusCode::OK);
    assert_eq!(
        read_json(lower_resp).await,
        json!({"updated": [{"roomId": room_id, "channelId": ch_a, "seenSeq": 3}]})
    );

    // 4. PATCH /api/channel/{channel_id} still works with zero route conflict
    let rename_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/channel/{ch_b}"))
                .header("content-type", "application/json")
                .body(Body::from(json!({"name": "重命名频道"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rename_resp.status(), StatusCode::OK);
    assert_eq!(read_json(rename_resp).await["name"], "重命名频道");

    // 5. Validation errors return 422 validation_error
    for bad_body in [
        json!({}),
        json!({"cursors": []}),
        json!({"cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": true}]}),
        json!({"cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": -1}]}),
        json!({"cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": 1}], "extra": 1}),
        json!({"cursors": [{"roomId": "bad\nroom", "channelId": ch_a, "seenSeq": 1}]}),
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/channel/read-cursors")
                    .header("content-type", "application/json")
                    .body(Body::from(bad_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(read_json(resp).await["code"], "validation_error");
    }

    // 6. Corrupt file on disk degrades GET to latestSeq without overwriting
    let corrupt_raw = "{broken-json";
    std::fs::write(&cursors_file, corrupt_raw).unwrap();
    let degraded = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/channel/message-heads")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(degraded.status(), StatusCode::OK);
    assert_eq!(
        read_json(degraded).await,
        json!([
            {"roomId": room_id, "channelId": ch_a, "latestSeq": 3, "seenSeq": 3},
            {"roomId": room_id, "channelId": ch_b, "latestSeq": 0, "seenSeq": 0},
            {"roomId": room_id, "channelId": ch_c, "latestSeq": 1, "seenSeq": 1},
        ])
    );
    assert_eq!(std::fs::read_to_string(&cursors_file).unwrap(), corrupt_raw);

    // 7. Save failure returns 503 read_cursors_save_failed
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        let err_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/channel/read-cursors")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": 99}]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(err_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            read_json(err_resp).await["code"],
            "read_cursors_save_failed"
        );
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    storage.pool().close().await;
}

#[derive(Default)]
struct MockSessionCloseAdapter {
    closed: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    fail_session: std::sync::Arc<std::sync::Mutex<Option<(String, DomainError)>>>,
}

impl crate::ports::RuntimeAdapterPort for MockSessionCloseAdapter {
    fn list_models<'a>(
        &'a self,
        _runtime: &'a str,
        _session_id: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "models": [] })) })
    }

    fn list_sessions<'a>(
        &'a self,
        _runtime: &'a str,
        _cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!([])) })
    }

    fn create_session<'a>(
        &'a self,
        _runtime: &'a str,
        _cwd: &'a str,
        _model: Option<&'a str>,
        _effort: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({})) })
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        _cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid })) })
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid })) })
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        let closed = self.closed.clone();
        let fail = self.fail_session.clone();
        Box::pin(async move {
            if let Some((target, err)) = fail.lock().unwrap().clone() {
                if target == sid {
                    return Err(err);
                }
            }
            closed.lock().unwrap().push(sid.clone());
            Ok(json!({ "sessionId": sid, "status": "closed" }))
        })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        _model: Option<&'a str>,
        _reasoning_effort: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid })) })
    }

    fn list_member_mcp<'a>(
        &'a self,
        _session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "servers": [] })) })
    }

    fn list_channel_skills<'a>(
        &'a self,
        _cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "skills": [], "errors": [] })) })
    }

    fn apply_codex_proxy<'a>(&'a self) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

fn run_git(cwd: &std::path::Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("git must execute");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_git_repo(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    run_git(dir, &["init", "-b", "main"]);
    run_git(dir, &["config", "user.email", "test@example.com"]);
    run_git(dir, &["config", "user.name", "Tester"]);
    std::fs::write(dir.join("README.md"), "hello\n").unwrap();
    run_git(dir, &["add", "."]);
    run_git(dir, &["commit", "-m", "initial"]);
}

#[tokio::test]
async fn worktree_http_lifecycle_unarchive_and_clear_end_to_end() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("http-wt.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let adapter = std::sync::Arc::new(MockSessionCloseAdapter::default());
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let state = AppState::new(cfg, storage.clone())
        .unwrap()
        .with_runtime_adapter(adapter.clone());
    let app = build_app(state);

    let repo = dir.path().join("repo");
    init_git_repo(&repo);
    run_git(&repo, &["branch", "release/v1"]);

    // Create room at repo root
    let room_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/room")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "RepoRoom", "workspacePath": repo.to_string_lossy()})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(room_resp.status(), StatusCode::CREATED);
    let room = read_json(room_resp).await;
    let room_id = room["id"].as_str().unwrap().to_string();

    // 1. GET /api/room/{id}/worktree-context
    let ctx_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/room/{room_id}/worktree-context"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ctx_resp.status(), StatusCode::OK);
    let ctx = read_json(ctx_resp).await;
    assert_eq!(ctx["isGitRepo"], true);
    assert_eq!(ctx["isRepositoryRoot"], true);
    assert_eq!(ctx["currentBranch"], "main");
    assert!(ctx["headCommit"].as_str().is_some_and(|s| s.len() == 40));
    assert!(ctx["headShortCommit"].as_str().is_some());
    assert!(ctx["branches"]
        .as_array()
        .unwrap()
        .contains(&json!("release/v1")));
    assert!(ctx["errorCode"].is_null());

    // 2. Reject worktreeName/baseBranch when useWorktree=false
    let bad_name = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{room_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "plain", "useWorktree": false, "worktreeName": "wt1"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_name.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        read_json(bad_name).await["code"],
        "worktree_name_requires_worktree"
    );

    let bad_base = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{room_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "plain", "useWorktree": false, "baseBranch": "main"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_base.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        read_json(bad_base).await["code"],
        "worktree_base_branch_requires_worktree"
    );

    // 3. Reject missing baseBranch with 422 worktree_base_branch_not_found
    let missing_base = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{room_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "name": "bad-wt",
                        "useWorktree": true,
                        "worktreeName": "bad-wt",
                        "baseBranch": "does-not-exist"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_base.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        read_json(missing_base).await["code"],
        "worktree_base_branch_not_found"
    );

    // 4. Create valid worktree channel
    let wt_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{room_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "name": "Feature WT",
                        "useWorktree": true,
                        "worktreeName": "feat1",
                        "baseBranch": "release/v1"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wt_resp.status(), StatusCode::CREATED);
    let wt_ch = read_json(wt_resp).await;
    let wt_ch_id = wt_ch["id"].as_str().unwrap().to_string();
    let wt_path = wt_ch["workingPath"].as_str().unwrap().to_string();
    assert_eq!(wt_ch["workspaceKind"], "worktree");
    assert_eq!(wt_ch["branch"], "conflua/feat1");
    assert_eq!(wt_ch["baseBranch"], "release/v1");
    assert!(wt_ch["baseCommit"].as_str().is_some_and(|s| s.len() == 40));
    assert!(std::path::Path::new(&wt_path).is_dir());

    // 5. Non-worktree channel preview returns 422 channel_not_worktree
    let default_ch = storage
        .list_channels(&room_id, Some("active"))
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.is_default)
        .unwrap();
    let non_wt_prev = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/channel/{}/worktree-removal-preview",
                    default_ch.id
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(non_wt_prev.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read_json(non_wt_prev).await["code"], "channel_not_worktree");

    // 6. Bind two sessions: one exclusive to wt_ch, one shared with default_ch
    let now = Utc::now();
    for sid in ["sess-only", "sess-shared"] {
        storage
            .upsert_session(
                &room_id,
                &Session {
                    id: sid.into(),
                    name: sid.into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
    }
    storage
        .insert_member(
            &room_id,
            &wt_ch_id,
            &Member {
                id: "ag-only".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-only".into()),
                group_id: None,
                name: "Only".into(),
                initials: "O".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    for (cid, mid) in [(&wt_ch_id, "ag-shared-1"), (&default_ch.id, "ag-shared-2")] {
        storage
            .insert_member(
                &room_id,
                cid,
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-shared".into()),
                    group_id: None,
                    name: "Shared".into(),
                    initials: "S".into(),
                    presence: Presence::Available,
                    activity: String::new(),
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

    // 7. Archive wt_ch with close_session=true -> closes sess-only, does NOT close sess-shared
    let arch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{wt_ch_id}/archive"))
                .header("content-type", "application/json")
                .body(Body::from(json!({"closeSession": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(arch_resp.status(), StatusCode::OK);
    assert_eq!(
        adapter.closed.lock().unwrap().as_slice(),
        &["sess-only".to_string()]
    );

    // 8. Unarchive name conflict detection & rename
    let dup_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{room_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Feature WT", "useWorktree": false}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup_resp.status(), StatusCode::CREATED);

    let unarch_conflict = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{wt_ch_id}/unarchive"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unarch_conflict.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(unarch_conflict).await["code"],
        "channel_name_conflict"
    );

    let unarch_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{wt_ch_id}/unarchive"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Feature WT Restored"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unarch_ok.status(), StatusCode::OK);
    assert_eq!(read_json(unarch_ok).await["name"], "Feature WT Restored");

    // 9. Channel clear actually clears messages & triggers clear resync event
    let mut msg = Message {
        id: "m-clear-1".into(),
        publication_id: None,
        seq: 0,
        sender_id: "ag-only".into(),
        sender_name: "Only".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "clear me".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic(&room_id, &wt_ch_id, &mut msg)
        .await
        .unwrap();
    let ev_before = storage.latest_event_id(&room_id, &wt_ch_id).await.unwrap();

    let clear_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{wt_ch_id}/clear"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(clear_resp.status(), StatusCode::OK);
    let clear_body = read_json(clear_resp).await;
    assert_eq!(clear_body["removedMessages"], 1);
    assert_eq!(clear_body["removedMembers"], 0);
    assert_eq!(clear_body["metadata"]["summary"]["totalMessages"], 0);

    let ev_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/channel/{wt_ch_id}/event?after_event_id={ev_before}"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read_json(ev_resp).await["resyncRequired"], true);

    // 10. Dirty worktree blocks delete_channel with remove_worktree=true
    std::fs::write(std::path::Path::new(&wt_path).join("dirty.txt"), "wip").unwrap();
    let dirty_del = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/channel/{wt_ch_id}?remove_worktree=true&delete_branch=true"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dirty_del.status(), StatusCode::CONFLICT);
    assert_eq!(read_json(dirty_del).await["code"], "worktree_dirty");

    // Commit file -> unmerged blocks without force_delete_branch=true, succeeds with force=true
    run_git(std::path::Path::new(&wt_path), &["add", "dirty.txt"]);
    run_git(
        std::path::Path::new(&wt_path),
        &["commit", "-m", "unmerged"],
    );
    let unmerged_del = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/channel/{wt_ch_id}?remove_worktree=true&delete_branch=true"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unmerged_del.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(unmerged_del).await["code"],
        "worktree_branch_unmerged"
    );

    let ok_del = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/channel/{wt_ch_id}?remove_worktree=true&delete_branch=true&force_delete_branch=true"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_del.status(), StatusCode::NO_CONTENT);
    assert!(!std::path::Path::new(&wt_path).exists());

    // 11. Delete room closes sess-shared now that no other room references it
    adapter.closed.lock().unwrap().clear();
    let del_room = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/room/{room_id}?close_session=true"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_room.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        adapter.closed.lock().unwrap().as_slice(),
        &["sess-shared".to_string()]
    );

    storage.pool().close().await;
}

#[tokio::test]
async fn unarchive_worktree_channel_rejects_missing_directory_and_partial_errors_work() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("http-wt-missing.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let adapter = std::sync::Arc::new(MockSessionCloseAdapter::default());
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let state = AppState::new(cfg, storage.clone())
        .unwrap()
        .with_runtime_adapter(adapter.clone());
    let app = build_app(state);

    let repo = dir.path().join("repo2");
    init_git_repo(&repo);
    let room_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/room")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "R2", "workspacePath": repo.to_string_lossy()}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let room_id = read_json(room_resp).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    let wt_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{room_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "WT2", "useWorktree": true, "worktreeName": "wt2"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wt_resp.status(), StatusCode::CREATED);
    let wt_ch = read_json(wt_resp).await;
    let wt_ch_id = wt_ch["id"].as_str().unwrap().to_string();
    let wt_path = wt_ch["workingPath"].as_str().unwrap().to_string();

    // Bind a session whose close will fail -> archive returns 409 channel_archive_partial
    let now = Utc::now();
    storage
        .upsert_session(
            &room_id,
            &Session {
                id: "sess-fail".into(),
                name: "fail".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: None,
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
            &room_id,
            &wt_ch_id,
            &Member {
                id: "ag-fail".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-fail".into()),
                group_id: None,
                name: "Fail".into(),
                initials: "F".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    *adapter.fail_session.lock().unwrap() = Some((
        "sess-fail".to_string(),
        DomainError::conflict("session_close_rejected", "close rejected"),
    ));

    let partial = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{wt_ch_id}/archive"))
                .header("content-type", "application/json")
                .body(Body::from(json!({"closeSession": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(partial.status(), StatusCode::CONFLICT);
    let partial_body = read_json(partial).await;
    assert_eq!(partial_body["code"], "channel_archive_partial");
    assert_eq!(partial_body["outcome"], "partial");
    assert_eq!(partial_body["channelId"], wt_ch_id);
    assert_eq!(
        partial_body["sessionCloseFailures"][0]["sessionId"],
        "sess-fail"
    );

    // Remove worktree dir on disk -> unarchive must reject with 409 channel_directory_missing
    std::fs::remove_dir_all(&wt_path).unwrap();
    let missing_unarch = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{wt_ch_id}/unarchive"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_unarch.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(missing_unarch).await["code"],
        "channel_directory_missing"
    );

    storage.pool().close().await;
}

#[tokio::test]
async fn update_room_rejects_relative_and_conflicting_workspace_paths() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("room_patch.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let state = AppState::new(cfg, storage.clone()).unwrap();
    let app = build_app(state);

    let repo_a = dir.path().join("repo-a");
    init_git_repo(&repo_a);
    let dir_b = dir.path().join("dir-b");
    let dir_c = dir.path().join("dir-c");
    std::fs::create_dir_all(&dir_b).unwrap();
    std::fs::create_dir_all(&dir_c).unwrap();

    let room_a_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/room")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Room A", "workspacePath": repo_a.to_string_lossy()})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(room_a_resp.status(), StatusCode::CREATED);
    let room_a = read_json(room_a_resp).await;
    let room_a_id = room_a["id"].as_str().unwrap().to_string();

    let wt_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{room_a_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "WT", "useWorktree": true, "worktreeName": "wt-conflict"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wt_resp.status(), StatusCode::CREATED);
    let wt_path = read_json(wt_resp).await["workingPath"]
        .as_str()
        .unwrap()
        .to_string();

    let room_b_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/room")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Room B", "workspacePath": dir_b.to_string_lossy()}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(room_b_resp.status(), StatusCode::CREATED);
    let room_b_id = read_json(room_b_resp).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Relative workspacePath -> 422 workspace_path_not_absolute
    let rel = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{room_b_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Room B", "workspacePath": "relative/path"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rel.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read_json(rel).await["code"], "workspace_path_not_absolute");

    // 2. Collides with Room A -> 409 workspace_room_exists
    let collide_room = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{room_b_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Room B", "workspacePath": repo_a.to_string_lossy()})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(collide_room.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(collide_room).await["code"],
        "workspace_room_exists"
    );

    // 3. Collides with Room A's worktree channel path -> 409 workspace_room_exists
    let collide_wt = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{room_b_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Room B", "workspacePath": wt_path}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(collide_wt.status(), StatusCode::CONFLICT);
    assert_eq!(read_json(collide_wt).await["code"], "workspace_room_exists");

    // 4. Own current path or new unused absolute path -> 200 OK
    let ok_same = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{room_b_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Room B Renamed", "workspacePath": dir_b.to_string_lossy()})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_same.status(), StatusCode::OK);

    let ok_new = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{room_b_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Room B Moved", "workspacePath": dir_c.to_string_lossy()})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_new.status(), StatusCode::OK);
    let moved = read_json(ok_new).await;
    assert_eq!(moved["name"], "Room B Moved");
    assert!(moved["workspacePath"].as_str().unwrap().ends_with("dir-c"));

    storage.pool().close().await;
}

#[tokio::test]
async fn repository_key_and_multi_runtime_channel_skills_contracts_work_end_to_end() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("phase4_http.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let prefs = std::sync::Arc::new(conflua_storage::PreferencesStore::new(
        dir.path().join("preferences.json"),
    ));
    let manager = std::sync::Arc::new(conflua_runtimes::manager::RuntimeManager::new(
        conflua_runtimes::manager::RuntimeManagerConfig::new(
            "http://127.0.0.1:0",
            dir.path().to_path_buf(),
        ),
        std::sync::Arc::new(move || prefs.load().unwrap_or_default()),
    ));
    let live_adapter =
        std::sync::Arc::new(crate::runtime_adapter::LiveRuntimeAdapter::new(manager));
    let state = AppState::new(cfg, storage.clone())
        .unwrap()
        .with_runtime_adapter(live_adapter);
    let app = build_app(state);

    let repo = dir.path().join("repo-shuttle");
    init_git_repo(&repo);
    let status = std::process::Command::new("git")
        .current_dir(&repo)
        .args([
            "remote",
            "add",
            "origin",
            "git@GitHub.com:LeonineW/Conflua.git",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    for (rel, name) in [
        (".agents/skills", "shared-skill"),
        (".claude/skills", "claude-only"),
        (".codex/skills", "codex-only"),
    ] {
        let sdir = repo.join(rel).join(name);
        std::fs::create_dir_all(&sdir).unwrap();
        std::fs::write(
            sdir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {name} desc\n---\nbody\n"),
        )
        .unwrap();
    }

    let created_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/room")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Shuttle", "workspacePath": repo.to_string_lossy()}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created_resp.status(), StatusCode::CREATED);
    let created_room = read_json(created_resp).await;
    assert_eq!(created_room["repositoryKey"], "github.com/leoninew/conflua");
    let room_id = created_room["id"].as_str().unwrap().to_string();

    let rooms_json = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/room")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        rooms_json[0]["repositoryKey"],
        "github.com/leoninew/conflua"
    );

    let ch_list = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/room/{room_id}/channel"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let ch_id = ch_list["channels"][0]["id"].as_str().unwrap().to_string();

    let meta = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/channel/{ch_id}/metadata"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(meta["room"]["repositoryKey"], "github.com/leoninew/conflua");

    let snap = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/channel/{ch_id}/snapshot"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(snap["room"]["repositoryKey"], "github.com/leoninew/conflua");

    // Multi-runtime skills intersection & validation
    let bad_rt = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/channel/{ch_id}/skills?runtime=unknown"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_rt.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_bool = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/channel/{ch_id}/skills?force_reload=maybe"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_bool.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let claude_only = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/api/channel/{ch_id}/skills?runtime=claude&force_reload=true"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let claude_names: Vec<&str> = claude_only["skills"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    assert!(claude_names.contains(&"shared-skill"));
    assert!(claude_names.contains(&"claude-only"));
    assert!(!claude_names.contains(&"codex-only"));

    let intersected = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/api/channel/{ch_id}/skills?runtime=claude&runtime=codex"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let inter_names: Vec<&str> = intersected["skills"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    assert!(inter_names.contains(&"shared-skill"));
    assert!(!inter_names.contains(&"claude-only"));
    assert!(!inter_names.contains(&"codex-only"));

    storage.pool().close().await;
}

#[derive(Default)]
struct MockClearAndSkillsAdapter {
    reachable: std::sync::Arc<std::sync::Mutex<Option<std::collections::HashSet<String>>>>,
    runtime_hints: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
    captured_runtimes: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    captured_force_reload: std::sync::Arc<std::sync::Mutex<bool>>,
}

impl crate::ports::RuntimeAdapterPort for MockClearAndSkillsAdapter {
    fn list_models<'a>(
        &'a self,
        _runtime: &'a str,
        _session_id: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "models": [] })) })
    }

    fn list_sessions<'a>(
        &'a self,
        _runtime: &'a str,
        _cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!([])) })
    }

    fn connected_sessions<'a>(
        &'a self,
        _session_ids: &'a [String],
    ) -> crate::ports::BoxFuture<'a, Result<std::collections::HashSet<String>, DomainError>> {
        let guard = self.reachable.lock().unwrap().clone();
        Box::pin(async move {
            match guard {
                Some(set) => Ok(set),
                None => Err(DomainError::unavailable("boom", "runtime down")),
            }
        })
    }

    fn resolve_session_runtime(&self, session_id: &str) -> Option<String> {
        self.runtime_hints.lock().unwrap().get(session_id).cloned()
    }

    fn create_session<'a>(
        &'a self,
        _runtime: &'a str,
        _cwd: &'a str,
        _model: Option<&'a str>,
        _effort: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({})) })
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        _cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid })) })
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid })) })
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        _model: Option<&'a str>,
        _reasoning_effort: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        Box::pin(async move { Ok(json!({ "sessionId": sid })) })
    }

    fn list_member_mcp<'a>(
        &'a self,
        _session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "servers": [] })) })
    }

    fn list_channel_skills<'a>(
        &'a self,
        _cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        Box::pin(async { Ok(json!({ "skills": [], "errors": [] })) })
    }

    fn list_channel_skills_for_runtimes<'a>(
        &'a self,
        _cwd: &'a str,
        runtimes: &'a [String],
        force_reload: bool,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        *self.captured_runtimes.lock().unwrap() = runtimes.to_vec();
        *self.captured_force_reload.lock().unwrap() = force_reload;
        Box::pin(async { Ok(json!({ "skills": [], "errors": [] })) })
    }

    fn apply_codex_proxy<'a>(&'a self) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn wave2_rooms_channels_contract_parity_p0_p1_p2() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("wave2-rooms.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let adapter = std::sync::Arc::new(MockClearAndSkillsAdapter::default());
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let state = AppState::new(cfg, storage.clone())
        .unwrap()
        .with_runtime_adapter(adapter.clone());
    let app = build_app(state);

    // P0-1: POST /api/room rejects relative path, accepts snake_case, returns 409 workspace_room_exists
    let rel_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/room")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Rel", "workspacePath": "rel/path"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rel_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        read_json(rel_resp).await["code"],
        "workspace_path_not_absolute"
    );

    let ws_dir = dir.path().join("ws-main");
    std::fs::create_dir_all(&ws_dir).unwrap();
    let created = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/room")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Main", "workspace_path": ws_dir.to_string_lossy()}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let room_json = read_json(created).await;
    assert_eq!(room_json["description"], "");
    assert!(room_json.as_object().unwrap().contains_key("repositoryKey"));
    assert!(room_json["repositoryKey"].is_null());
    let room_id = room_json["id"].as_str().unwrap().to_string();

    let dup = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/room")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"name": "Dup", "workspacePath": ws_dir.to_string_lossy()}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup.status(), StatusCode::CONFLICT);
    assert_eq!(read_json(dup).await["code"], "workspace_room_exists");

    let ch_list = read_json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/room/{room_id}/channel"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let default_ch_id = ch_list["channels"][0]["id"].as_str().unwrap().to_string();

    // P0-2 & P2-1: 205 events -> limit=200 hasMore=true and exact 4-key RoomEvent projection
    for idx in 0..205 {
        storage
            .append_room_event(
                &room_id,
                &default_ch_id,
                "message",
                &format!("e{idx}"),
                None,
            )
            .await
            .unwrap();
    }
    let ev_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/channel/{default_ch_id}/event?after_event_id=0&limit=200"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ev_resp.status(), StatusCode::OK);
    let ev_page = read_json(ev_resp).await;
    assert_eq!(ev_page["events"].as_array().unwrap().len(), 200);
    assert_eq!(ev_page["hasMore"], true);
    let first_ev_obj = ev_page["events"][0].as_object().unwrap();
    assert_eq!(first_ev_obj.len(), 4);
    assert!(first_ev_obj.contains_key("eventId"));
    assert!(first_ev_obj.contains_key("kind"));
    assert!(first_ev_obj.contains_key("entityId"));
    assert!(first_ev_obj.contains_key("messageId"));

    // P1-7: Invalid query params return 422 JSON validation_error
    for uri in [
        format!("/api/room/{room_id}/channel?status=bogus"),
        format!("/api/room/{room_id}/channel?limit=0"),
        format!("/api/room/{room_id}/channel?limit=abc"),
        format!("/api/channel/{default_ch_id}/event?after_event_id=-1"),
        format!("/api/channel/{default_ch_id}/event?limit=201"),
        format!("/api/channel/{default_ch_id}/snapshot?limit="),
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(&uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY, "uri={uri}");
        assert_eq!(read_json(resp).await["code"], "validation_error");
    }

    // P0-3 & P1-3: clear checks X-Conflua-Session-Id, connected_sessions failure (503) & retires dead members
    let now = Utc::now();
    for (sid, rt) in [
        ("sess-alive", "legacy"),
        ("sess-dead", "codex"),
        ("sess-external", "claude"),
    ] {
        storage
            .upsert_session(
                &room_id,
                &Session {
                    id: sid.into(),
                    name: sid.into(),
                    provider: "codex".into(),
                    runtime: rt.into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
    }
    storage
        .insert_member(
            &room_id,
            &default_ch_id,
            &Member {
                id: "ag-alive".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-alive".into()),
                group_id: None,
                name: "Alive".into(),
                initials: "A".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &default_ch_id,
            &Member {
                id: "ag-dead".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-dead".into()),
                group_id: None,
                name: "Dead".into(),
                initials: "D".into(),
                presence: Presence::Offline,
                activity: String::new(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &default_ch_id,
            &Member {
                id: "ag-external".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-external".into()),
                group_id: None,
                name: "External".into(),
                initials: "E".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "claude".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::External,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    // Unbound caller rejected with 404 session_not_joined
    let unauth_clear = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{default_ch_id}/clear"))
                .header("x-conflua-session-id", "not-in-channel")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth_clear.status(), StatusCode::NOT_FOUND);
    assert_eq!(read_json(unauth_clear).await["code"], "session_not_joined");

    // Runtime failure on connected_sessions -> 503 session_metadata_unavailable
    *adapter.reachable.lock().unwrap() = None;
    let fail_clear = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{default_ch_id}/clear"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fail_clear.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        read_json(fail_clear).await["code"],
        "session_metadata_unavailable"
    );

    // Reachable = {sess-alive} -> ag-dead retired, removedMembers = 1
    let mut reachable_set = std::collections::HashSet::new();
    reachable_set.insert("sess-alive".to_string());
    *adapter.reachable.lock().unwrap() = Some(reachable_set);
    let ok_clear = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{default_ch_id}/clear"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_clear.status(), StatusCode::OK);
    let clear_body = read_json(ok_clear).await;
    assert_eq!(clear_body["removedMembers"], 1);
    assert!(storage
        .find_member(&room_id, &default_ch_id, "ag-dead")
        .await
        .unwrap()
        .is_none());
    assert!(storage
        .find_member(&room_id, &default_ch_id, "ag-alive")
        .await
        .unwrap()
        .is_some());
    // External session member is preserved even though sess-external is not in connected_sessions
    assert!(storage
        .find_member(&room_id, &default_ch_id, "ag-external")
        .await
        .unwrap()
        .is_some());

    // Channel with ONLY an external agent member succeeds even when runtime metadata is unavailable
    storage
        .delete_member(&room_id, &default_ch_id, "ag-alive", Utc::now())
        .await
        .unwrap();
    *adapter.reachable.lock().unwrap() = None;
    let ext_only_clear = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{default_ch_id}/clear"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ext_only_clear.status(), StatusCode::OK);
    assert_eq!(read_json(ext_only_clear).await["removedMembers"], 0);
    assert!(storage
        .find_member(&room_id, &default_ch_id, "ag-external")
        .await
        .unwrap()
        .is_some());
    // Clean up external member and restore managed binding for subsequent skills assertion
    storage
        .delete_member(&room_id, &default_ch_id, "ag-external", Utc::now())
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &default_ch_id,
            &Member {
                id: "ag-alive-2".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-alive".into()),
                group_id: None,
                name: "Alive".into(),
                initials: "A".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    // P1-6: skills falls back to resolve_session_runtime when session not in DB sessions table
    adapter
        .runtime_hints
        .lock()
        .unwrap()
        .insert("sess-alive".to_string(), "grok".to_string());
    let sk_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/channel/{default_ch_id}/skills?force_reload=true"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sk_resp.status(), StatusCode::OK);
    assert_eq!(
        adapter.captured_runtimes.lock().unwrap().as_slice(),
        &["grok".to_string()]
    );
    assert!(*adapter.captured_force_reload.lock().unwrap());

    // P1-2: snapshot rejects missing/empty member_id -> 404 member_not_found & invalid image mode -> 422
    let empty_mid = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/channel/{default_ch_id}/snapshot?member_id="))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(empty_mid.status(), StatusCode::NOT_FOUND);
    assert_eq!(read_json(empty_mid).await["code"], "member_not_found");

    let bad_img_hdr = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/channel/{default_ch_id}/snapshot"))
                .header("x-conflua-image-paths", "bogus")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_img_hdr.status(), StatusCode::UNPROCESSABLE_ENTITY);

    storage.pool().close().await;
}

async fn read_ws_frame(stream: &mut tokio::net::TcpStream) -> (u8, Vec<u8>) {
    use tokio::io::AsyncReadExt as _;

    let mut hdr = [0u8; 2];
    stream.read_exact(&mut hdr).await.unwrap();
    let opcode = hdr[0] & 0x0F;
    let len_byte = hdr[1] & 0x7F;
    let payload_len: usize = if len_byte < 126 {
        len_byte as usize
    } else if len_byte == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext).await.unwrap();
        u16::from_be_bytes(ext) as usize
    } else {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext).await.unwrap();
        u64::from_be_bytes(ext) as usize
    };
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        stream.read_exact(&mut payload).await.unwrap();
    }
    (opcode, payload)
}

async fn read_ws_json_timeout(
    stream: &mut tokio::net::TcpStream,
    timeout: std::time::Duration,
) -> Value {
    let (opcode, payload) = tokio::time::timeout(timeout, read_ws_frame(stream))
        .await
        .expect("timed out waiting for WebSocket frame");
    assert_eq!(opcode, 1, "expected WebSocket text frame");
    serde_json::from_slice(&payload).unwrap()
}

async fn connect_ws(addr: std::net::SocketAddr, path: &str) -> tokio::net::TcpStream {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut resp = Vec::new();
    let mut byte = [0u8; 1];
    while !resp.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        resp.push(byte[0]);
    }
    let header_str = String::from_utf8_lossy(&resp);
    assert!(
        header_str.starts_with("HTTP/1.1 101"),
        "expected 101 Switching Protocols, got: {header_str}"
    );
    stream
}

async fn setup_ws_two_channels() -> (
    tempfile::TempDir,
    Storage,
    AppState,
    axum::Router,
    String,
    String,
    String,
    String,
) {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ws-event-stream.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let state = AppState::new(cfg, storage.clone()).unwrap();
    let app = build_app(state.clone());

    let now = Utc::now();
    let ws_path = dir.path().to_string_lossy().to_string();
    let room_id = "r_ws_1".to_string();
    let ch1 = "ch_ws_1".to_string();
    let ch2 = "ch_ws_2".to_string();
    let human_id = "m_ws_human".to_string();
    let agent_id = "m_ws_agent".to_string();

    storage
        .insert_room(&Room {
            id: room_id.clone(),
            name: "WS Room".into(),
            workspace_path: ws_path.clone(),
            raw_workspace_path: ws_path.clone(),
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
            &room_id,
            &Session {
                id: "sess-ws-agent".into(),
                name: "WS Agent".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: None,
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(now),
                can_rename: false,
            },
        )
        .await
        .unwrap();
    for (cid, name, is_default) in [(&ch1, "Main", true), (&ch2, "Other", false)] {
        storage
            .insert_channel(&Channel {
                id: cid.clone(),
                room_id: room_id.clone(),
                name: name.into(),
                description: String::new(),
                working_path: ws_path.clone(),
                is_default,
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
                &room_id,
                cid,
                &Member {
                    id: human_id.clone(),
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                &room_id,
                cid,
                &Member {
                    id: agent_id.clone(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-ws-agent".into()),
                    group_id: None,
                    name: "后端".into(),
                    initials: "后".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: String::new(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::External,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }
    (dir, storage, state, app, room_id, ch1, ch2, agent_id)
}

#[tokio::test]
async fn event_stream_ws_wakes_immediately_on_message_and_task_writes() {
    let (_dir, storage, _state, app, _room_id, ch1, _ch2, agent_id) = setup_ws_two_channels().await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_app = app.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, server_app).await.unwrap();
    });

    let mut ws = connect_ws(
        addr,
        &format!("/api/channel/{ch1}/event/stream?after_event_id=0"),
    )
    .await;

    // Initial page is empty.
    let initial = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert_eq!(initial["events"].as_array().unwrap().len(), 0);
    assert_eq!(initial["hasMore"], false);

    // 1. Publishing a message wakes WS strictly below the 3s keepalive interval.
    let t_msg = tokio::time::Instant::now();
    let msg_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{ch1}/message"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "content": "instant wakeup test",
                        "publicationId": "pub-ws-wakeup-1",
                        "mentionedMemberIds": [agent_id]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(msg_resp.status(), StatusCode::CREATED);
    let msg_frame = read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(1200)).await;
    assert!(
        t_msg.elapsed() < std::time::Duration::from_millis(1200),
        "message wakeup took {:?}",
        t_msg.elapsed()
    );
    let msg_events = msg_frame["events"].as_array().unwrap();
    assert!(msg_events.iter().any(|ev| ev["kind"] == "message"));

    // 2. Creating a task wakes WS strictly below the 3s keepalive interval.
    let t_task_create = tokio::time::Instant::now();
    let task_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{ch1}/task"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "title": "Instant WS task"
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(task_resp.status(), StatusCode::CREATED);
    let created_task = read_json(task_resp).await;
    let task_id = created_task["id"].as_str().unwrap().to_string();

    let task_create_frame =
        read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(1200)).await;
    assert!(
        t_task_create.elapsed() < std::time::Duration::from_millis(1200),
        "task create wakeup took {:?}",
        t_task_create.elapsed()
    );
    assert!(task_create_frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|ev| ev["kind"] == "task" && ev["entityId"] == task_id));

    // 3. Updating the task wakes WS strictly below the 3s keepalive interval.
    let t_task_patch = tokio::time::Instant::now();
    let patch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/channel/{ch1}/task/{task_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "status": "in_progress",
                        "note": "working"
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), StatusCode::OK);
    let task_patch_frame =
        read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(1200)).await;
    assert!(
        t_task_patch.elapsed() < std::time::Duration::from_millis(1200),
        "task update wakeup took {:?}",
        t_task_patch.elapsed()
    );
    assert!(task_patch_frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|ev| ev["kind"] == "task" && ev["entityId"] == task_id));

    drop(ws);
    server.abort();
    storage.pool().close().await;
}

#[tokio::test]
async fn event_stream_ws_cross_channel_writes_do_not_push_or_starve_keepalive() {
    let (_dir, storage, state, _app, room_id, ch1, ch2, _human_id) = setup_ws_two_channels().await;

    let keepalive = std::time::Duration::from_millis(250);
    let ch1_route = ch1.clone();
    let room_route = room_id.clone();
    let router = Router::new()
        .route(
            "/test/event/stream",
            get(move |State(st): State<AppState>, ws: WebSocketUpgrade| {
                let r = room_route.clone();
                let c = ch1_route.clone();
                async move {
                    ws.on_upgrade(move |socket| {
                        run_channel_event_stream_with_keepalive(socket, st, r, c, 0, 100, keepalive)
                    })
                }
            }),
        )
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let mut ws = connect_ws(addr, "/test/event/stream").await;
    let initial = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert_eq!(initial["events"].as_array().unwrap().len(), 0);
    assert_eq!(initial["nextEventId"], 0);

    // Emit rapid unrelated writes on ch2 every 40ms (> 6x per keepalive window).
    // They must NOT trigger spurious frames on ch1 AND must NOT reset ch1's keepalive deadline.
    let writer_storage = storage.clone();
    let writer_room = room_id.clone();
    let writer_ch2 = ch2.clone();
    let writer = tokio::spawn(async move {
        for idx in 0..10 {
            writer_storage
                .append_room_event(
                    &writer_room,
                    &writer_ch2,
                    "message",
                    &format!("m-{idx}"),
                    None,
                )
                .await
                .unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        }
    });

    let t_hb1 = tokio::time::Instant::now();
    let hb1 = read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(600)).await;
    let elapsed1 = t_hb1.elapsed();
    assert!(
        elapsed1 >= std::time::Duration::from_millis(180),
        "cross-channel writes must not cause early spurious push on ch1 (got frame in {elapsed1:?})"
    );
    assert!(
        elapsed1 < std::time::Duration::from_millis(480),
        "cross-channel writes must not starve keepalive deadline (got frame in {elapsed1:?})"
    );
    assert_eq!(hb1["events"].as_array().unwrap().len(), 0);
    assert_eq!(hb1["nextEventId"], 0);
    assert_eq!(hb1["hasMore"], false);
    assert_eq!(hb1["resyncRequired"], false);

    // Second idle keepalive also arrives on schedule without disconnect.
    let hb2 = read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(600)).await;
    assert_eq!(hb2["events"].as_array().unwrap().len(), 0);
    assert_eq!(hb2["nextEventId"], 0);

    writer.await.unwrap();
    drop(ws);
    server.abort();
    storage.pool().close().await;
}

#[tokio::test]
async fn event_stream_ws_production_3s_keepalive_stays_alive_and_wakes_after_idle() {
    let (_dir, storage, _state, app, _room_id, ch1, _ch2, agent_id) = setup_ws_two_channels().await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_app = app.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, server_app).await.unwrap();
    });

    let mut ws = connect_ws(
        addr,
        &format!("/api/channel/{ch1}/event/stream?after_event_id=0"),
    )
    .await;
    let initial = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert_eq!(initial["events"].as_array().unwrap().len(), 0);

    // Production 3s keepalive arrives strictly below frontend 6s watchdog, with empty heartbeat payload.
    let t_idle = tokio::time::Instant::now();
    let hb = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(5)).await;
    let idle_elapsed = t_idle.elapsed();
    assert!(
        idle_elapsed >= std::time::Duration::from_millis(2500)
            && idle_elapsed < std::time::Duration::from_millis(4500),
        "expected ~3s keepalive interval, got {idle_elapsed:?}"
    );
    assert_eq!(hb["events"].as_array().unwrap().len(), 0);
    assert_eq!(hb["hasMore"], false);
    assert_eq!(hb["resyncRequired"], false);

    // After idle keepalive, connection remains live and wakes strictly below the 3s keepalive on new write.
    let t_wake = tokio::time::Instant::now();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/channel/{ch1}/message"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "content": "post-idle wakeup",
                        "publicationId": "pub-ws-post-idle-1",
                        "mentionedMemberIds": [agent_id]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let wake_frame = read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(1200)).await;
    assert!(
        t_wake.elapsed() < std::time::Duration::from_millis(1200),
        "post-idle wakeup took {:?}",
        t_wake.elapsed()
    );
    assert!(wake_frame["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|ev| ev["kind"] == "message"));

    drop(ws);
    server.abort();
    storage.pool().close().await;
}

#[tokio::test]
async fn concurrent_activity_and_metadata_aggregation_returns_consistent_summary() {
    let (_dir, storage, state, app, room_id, ch1, _ch2, agent_id) = setup_ws_two_channels().await;

    // Publish two messages targeting the agent to generate messages, deliveries, and events.
    for idx in 1..=2 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{ch1}/message"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "content": format!("concurrent check {idx}"),
                            "publicationId": format!("pub-concurrent-{idx}"),
                            "mentionedMemberIds": [agent_id]
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
    }

    let (summary, event_id) = build_activity_fields(&state, &room_id, &ch1).await.unwrap();
    assert_eq!(summary["totalMessages"], 2);
    assert_eq!(summary["queuedCount"], 2);
    assert!(event_id > 0);

    let ch = storage.get_channel(&ch1).await.unwrap();
    let meta = build_metadata_object(&state, &ch).await.unwrap();
    assert_eq!(meta.get("summary").unwrap(), &summary);
    assert_eq!(meta.get("eventId").unwrap(), &json!(event_id));
    assert_eq!(meta.get("room").unwrap()["id"], room_id);
    assert_eq!(meta.get("members").unwrap().as_array().unwrap().len(), 2);

    storage.pool().close().await;
}

#[tokio::test]
async fn direct_room_guards_protect_delete_workspace_path_worktree_and_repo_key() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("direct-guards.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();
    let app = crate::build_app(state);

    let chats_dir = dir.path().join("chats");
    let other_dir = dir.path().join("other");
    std::fs::create_dir_all(&other_dir).unwrap();
    let direct_room = storage
        .ensure_default_direct_room(&chats_dir)
        .await
        .unwrap();
    let direct_id = direct_room.id.clone();

    // 1. list_rooms returns roomKind = "direct" and repositoryKey = null
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/room")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let listed = read_json(list_resp).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["roomKind"], "direct");
    assert!(listed[0]["repositoryKey"].is_null());

    // 2. delete_room is rejected with 409 system_room_protected
    let del_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/room/{direct_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_resp.status(), StatusCode::CONFLICT);
    assert_eq!(read_json(del_resp).await["code"], "system_room_protected");
    assert!(storage.find_room(&direct_id).await.unwrap().is_some());

    // 3. update_room changing workspacePath is rejected with 409 system_room_protected
    let bad_upd = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{direct_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "name": "Renamed",
                        "workspacePath": other_dir.to_string_lossy().to_string(),
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_upd.status(), StatusCode::CONFLICT);
    assert_eq!(read_json(bad_upd).await["code"], "system_room_protected");

    // 4. update_room on direct room is rejected outright (even name-only or same workspacePath)
    let name_only_upd = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{direct_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "name": "Chats Updated",
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(name_only_upd.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(name_only_upd).await["code"],
        "system_room_protected"
    );

    let same_path_upd = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{direct_id}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "name": "Chats Updated",
                        "workspacePath": direct_room.workspace_path,
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(same_path_upd.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(same_path_upd).await["code"],
        "system_room_protected"
    );

    // 5. create_channel with useWorktree = true is rejected with 409 worktree_not_supported
    let wt_ch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{direct_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "name": "wt-denied",
                        "useWorktree": true,
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wt_ch_resp.status(), StatusCode::CONFLICT);
    assert_eq!(
        read_json(wt_ch_resp).await["code"],
        "worktree_not_supported"
    );

    // 6. create_channel with useWorktree = false succeeds
    let plain_ch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/room/{direct_id}/channel"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "name": "topic-1",
                        "useWorktree": false,
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(plain_ch_resp.status(), StatusCode::CREATED);

    // 7. worktree-context returns non-git unsupported semantics cleanly
    let ctx_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/room/{direct_id}/worktree-context"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ctx_resp.status(), StatusCode::OK);
    let ctx = read_json(ctx_resp).await;
    assert_eq!(ctx["isGitRepo"], false);
    assert_eq!(ctx["isRepositoryRoot"], false);
    assert_eq!(ctx["errorCode"], "worktree_not_supported");

    storage.pool().close().await;
}

#[tokio::test]
async fn direct_room_inside_git_repo_never_leaks_repository_key() {
    let dir = tempdir().unwrap();
    let repo_root = dir.path().join("monorepo");
    let chats_dir = repo_root.join("data").join("chats");
    std::fs::create_dir_all(&chats_dir).unwrap();

    // Initialize a real Git repo with an origin remote so RepositoryKeyResolver resolves a key.
    let run_git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo_root)
            .status()
            .expect("git must be installed");
        assert!(status.success(), "git {args:?} failed");
    };
    run_git(&["init"]);
    run_git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/example/direct-room-check.git",
    ]);

    let db_path = dir.path().join("direct-git-repo.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();
    let app = crate::build_app(state.clone());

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

    // Also add a normal project room pointing to the same repo root.
    let repo_norm = std::fs::canonicalize(&repo_root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    let now = Utc::now();
    storage
        .insert_room(&Room {
            id: "r_proj_git".into(),
            name: "Repo Project".into(),
            workspace_path: repo_norm.clone(),
            raw_workspace_path: repo_norm,
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();

    // 1. Direct AppState helper checks (covers sync, async, fresh, and batch peer-projects paths).
    let mut rooms = storage.list_rooms().await.unwrap();
    // Seed with non-empty stale value to prove direct rooms are explicitly cleared without probing.
    for r in &mut rooms {
        if r.is_direct() {
            r.repository_key = Some("stale-leak".into());
        }
    }
    state.attach_rooms_repository_keys_async(&mut rooms).await;
    let d_batch = rooms.iter().find(|r| r.id == direct_room.id).unwrap();
    let p_batch = rooms.iter().find(|r| r.id == "r_proj_git").unwrap();
    assert!(d_batch.repository_key.is_none());
    assert!(p_batch.repository_key.is_some());

    let mut d_sync = d_batch.clone();
    d_sync.repository_key = Some("stale-sync".into());
    state.attach_room_repository_key(&mut d_sync);
    assert!(d_sync.repository_key.is_none());

    let mut d_async = d_batch.clone();
    d_async.repository_key = Some("stale-async".into());
    state.attach_room_repository_key_async(&mut d_async).await;
    assert!(d_async.repository_key.is_none());

    let mut d_fresh = d_batch.clone();
    d_fresh.repository_key = Some("stale-fresh".into());
    state
        .attach_room_repository_key_fresh_async(&mut d_fresh)
        .await;
    assert!(d_fresh.repository_key.is_none());

    // 2. HTTP list_rooms and channel snapshot keep repositoryKey == null on direct, and PATCH rejects edits.
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/room")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_json = read_json(list_resp).await;
    let list_arr = list_json.as_array().unwrap();
    let direct_listed = list_arr.iter().find(|r| r["id"] == direct_room.id).unwrap();
    let proj_listed = list_arr.iter().find(|r| r["id"] == "r_proj_git").unwrap();
    assert!(direct_listed["repositoryKey"].is_null());
    assert!(proj_listed["repositoryKey"].is_string());

    let upd_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/room/{}", direct_room.id))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "name": "Chats Renamed" })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upd_resp.status(), StatusCode::CONFLICT);
    assert_eq!(read_json(upd_resp).await["code"], "system_room_protected");

    let snap_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/channel/{}/snapshot", direct_ch.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(snap_resp.status(), StatusCode::OK);
    let snap_json = read_json(snap_resp).await;
    assert!(snap_json["room"]["repositoryKey"].is_null());

    storage.pool().close().await;
}

#[derive(Default)]
struct RemovalTrackingRoomAdapter {
    removal_closed: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    explicit_closed: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    fail_sessions: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, DomainError>>>,
    delay: std::sync::Arc<std::sync::Mutex<Option<std::time::Duration>>>,
    barrier: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<tokio::sync::Barrier>>>>,
    in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    max_in_flight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl crate::ports::RuntimeAdapterPort for RemovalTrackingRoomAdapter {
    fn list_models<'a>(
        &'a self,
        runtime: &'a str,
        session_id: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.list_models(runtime, session_id)
    }

    fn list_sessions<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.list_sessions(runtime, cwd)
    }

    fn create_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.resume_session(session_id, cwd)
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.interrupt_session(session_id)
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        let explicit = self.explicit_closed.clone();
        Box::pin(async move {
            explicit.lock().unwrap().push(sid.clone());
            Ok(json!({ "sessionId": sid, "status": "closed" }))
        })
    }

    fn close_session_on_removal<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        let sid = session_id.to_string();
        let removal = self.removal_closed.clone();
        let fails = self.fail_sessions.clone();
        let delay = *self.delay.lock().unwrap();
        let barrier = self.barrier.lock().unwrap().clone();
        let in_flight = self.in_flight.clone();
        let max_in_flight = self.max_in_flight.clone();
        Box::pin(async move {
            let cur = in_flight.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            max_in_flight.fetch_max(cur, std::sync::atomic::Ordering::SeqCst);
            if let Some(b) = barrier {
                b.wait().await;
            }
            if let Some(d) = delay {
                tokio::time::sleep(d).await;
            }
            in_flight.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            removal.lock().unwrap().push(sid.clone());
            if let Some(err) = fails.lock().unwrap().get(&sid).cloned() {
                return Err(err);
            }
            Ok(json!({ "sessionId": sid, "status": "closed" }))
        })
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.update_session_model(
            session_id,
            model,
            reasoning_effort,
        )
    }

    fn list_member_mcp<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.list_member_mcp(session_id)
    }

    fn list_channel_skills<'a>(
        &'a self,
        cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.list_channel_skills(cwd)
    }

    fn apply_codex_proxy<'a>(&'a self) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.apply_codex_proxy()
    }
}

#[tokio::test]
async fn close_unreferenced_sessions_uses_removal_fast_path_and_bounded_concurrency() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("http-rooms-fast-close.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let adapter = std::sync::Arc::new(RemovalTrackingRoomAdapter::default());
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let state = AppState::new(cfg, storage.clone())
        .unwrap()
        .with_runtime_adapter(adapter.clone());
    let app = build_app(state.clone());

    let now = Utc::now();
    let room_id = "r_fast_close".to_string();
    storage
        .insert_room(&Room {
            id: room_id.clone(),
            name: "Fast Close Room".into(),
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
    for (cid, name, is_default) in [
        ("c_arch", "ArchiveMe", false),
        ("c_del", "DeleteMe", false),
        ("c_keep", "KeepMe", true),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: room_id.clone(),
                name: name.into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default,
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

    let add_bound = |cid: &'static str, mid: &'static str, sid: &'static str| {
        let storage = storage.clone();
        let room_id = room_id.clone();
        async move {
            storage
                .upsert_session(
                    &room_id,
                    &Session {
                        id: sid.into(),
                        name: sid.into(),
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
                    &room_id,
                    cid,
                    &Member {
                        id: mid.into(),
                        kind: MemberKind::Agent,
                        session_id: Some(sid.into()),
                        group_id: None,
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
    };

    // 1. Barrier proof: 4 unreferenced sessions must run concurrently (deadlocks if serial).
    *adapter.barrier.lock().unwrap() = Some(std::sync::Arc::new(tokio::sync::Barrier::new(4)));
    let barrier_ids: Vec<String> = (1..=4).map(|i| format!("b-{i}")).collect();
    let (closed_b, failures_b) = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        super::close_unreferenced_sessions(&state, &barrier_ids),
    )
    .await
    .expect("close_unreferenced_sessions must execute concurrently");
    assert!(failures_b.is_empty());
    assert_eq!(closed_b, barrier_ids);
    *adapter.barrier.lock().unwrap() = None;

    // 2. Bounded concurrency proof: 10 sessions capped at <= 8 in flight, preserves order & outcomes.
    add_bound("c_keep", "m_bound", "s-bound").await;
    adapter.removal_closed.lock().unwrap().clear();
    adapter
        .max_in_flight
        .store(0, std::sync::atomic::Ordering::SeqCst);
    *adapter.delay.lock().unwrap() = Some(std::time::Duration::from_millis(30));
    {
        let mut fails = adapter.fail_sessions.lock().unwrap();
        fails.insert(
            "u-2".into(),
            DomainError::conflict("session_not_found", "not found"),
        );
        fails.insert(
            "u-5".into(),
            DomainError::conflict("session_close_rejected", "rejected"),
        );
    }
    let mut batch: Vec<String> = (0..10).map(|i| format!("u-{i}")).collect();
    batch.push("s-bound".into());
    let (closed_batch, failures_batch) = super::close_unreferenced_sessions(&state, &batch).await;
    let peak = adapter
        .max_in_flight
        .load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        (2..=8).contains(&peak),
        "expected peak concurrency in 2..=8, got {peak}"
    );
    assert_eq!(closed_batch.len(), 9);
    assert_eq!(closed_batch[0], "u-0");
    assert_eq!(closed_batch[2], "u-2");
    assert_eq!(closed_batch[8], "u-9");
    assert_eq!(failures_batch.len(), 1);
    assert_eq!(failures_batch[0].session_id, "u-5");
    assert_eq!(failures_batch[0].code, "session_close_rejected");
    assert!(!adapter
        .removal_closed
        .lock()
        .unwrap()
        .contains(&"s-bound".to_string()));
    assert!(adapter.explicit_closed.lock().unwrap().is_empty());
    *adapter.delay.lock().unwrap() = None;
    adapter.fail_sessions.lock().unwrap().clear();

    // 3. archive_channel, delete_channel, and delete_room all call close_session_on_removal.
    add_bound("c_arch", "m_arch", "s-arch").await;
    add_bound("c_del", "m_del", "s-del").await;
    adapter.removal_closed.lock().unwrap().clear();

    let arch = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/channel/c_arch/archive")
                .header("content-type", "application/json")
                .body(Body::from(json!({"closeSession": true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(arch.status(), StatusCode::OK);
    assert_eq!(
        adapter.removal_closed.lock().unwrap().as_slice(),
        &["s-arch".to_string()]
    );

    let del_ch = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/channel/c_del?close_session=true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_ch.status(), StatusCode::NO_CONTENT);
    assert!(adapter
        .removal_closed
        .lock()
        .unwrap()
        .contains(&"s-del".to_string()));

    let del_room = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/room/{room_id}?close_session=true"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_room.status(), StatusCode::NO_CONTENT);
    assert!(adapter
        .removal_closed
        .lock()
        .unwrap()
        .contains(&"s-bound".to_string()));
    assert!(
        adapter.explicit_closed.lock().unwrap().is_empty(),
        "removal endpoints must not invoke explicit close_session"
    );

    storage.pool().close().await;
}

struct HubBackedRoomAdapter {
    hub: conflua_runtimes::terminal::TerminalHub,
}

impl crate::ports::RuntimeAdapterPort for HubBackedRoomAdapter {
    fn list_models<'a>(
        &'a self,
        runtime: &'a str,
        session_id: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.list_models(runtime, session_id)
    }

    fn list_sessions<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.list_sessions(runtime, cwd)
    }

    fn create_session<'a>(
        &'a self,
        runtime: &'a str,
        cwd: &'a str,
        model: Option<&'a str>,
        effort: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
    }

    fn resume_session<'a>(
        &'a self,
        session_id: &'a str,
        cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.resume_session(session_id, cwd)
    }

    fn interrupt_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.interrupt_session(session_id)
    }

    fn close_session<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.close_session(session_id)
    }

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.update_session_model(
            session_id,
            model,
            reasoning_effort,
        )
    }

    fn list_member_mcp<'a>(
        &'a self,
        session_id: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.list_member_mcp(session_id)
    }

    fn list_channel_skills<'a>(
        &'a self,
        cwd: &'a str,
    ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.list_channel_skills(cwd)
    }

    fn apply_codex_proxy<'a>(&'a self) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
        crate::ports::NoopRuntimeAdapterPort.apply_codex_proxy()
    }

    fn terminal_hub(&self) -> Option<conflua_runtimes::terminal::TerminalHub> {
        Some(self.hub.clone())
    }
}

#[tokio::test]
async fn event_stream_ws_hydrates_and_streams_member_activity_progress() {
    use conflua_domain::models::{ConfluaMcpCategory, ConfluaMcpSummary};
    use conflua_runtimes::terminal::{
        TerminalActivityEvent, TerminalHub, TerminalStepKind, TerminalTurnStatus,
    };
    use std::collections::BTreeMap;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("ws-member-progress.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let hub = TerminalHub::default();
    let adapter = std::sync::Arc::new(HubBackedRoomAdapter { hub: hub.clone() });
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let state = AppState::new(cfg, storage.clone())
        .unwrap()
        .with_runtime_adapter(adapter);
    let app = build_app(state);

    let now = Utc::now();
    let ws_path = dir.path().to_string_lossy().to_string();
    let room_id = "r_prog_1".to_string();
    let ch1 = "ch_prog_1".to_string();
    let ch2 = "ch_prog_2".to_string();
    let sess_ch1 = "Sess-Ch1-Agent";
    let sess_ch2 = "sess-ch2-other";
    let sess_dynamic = "sess-ch1-dynamic";

    storage
        .insert_room(&Room {
            id: room_id.clone(),
            name: "Progress Room".into(),
            workspace_path: ws_path.clone(),
            raw_workspace_path: ws_path.clone(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    for (sid, name) in [
        (sess_ch1, "Agent 1"),
        (sess_ch2, "Agent 2"),
        (sess_dynamic, "Agent Dynamic"),
    ] {
        storage
            .upsert_session(
                &room_id,
                &Session {
                    id: sid.into(),
                    name: name.into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
    }
    for (cid, name, is_default, sid, mid) in [
        (&ch1, "Main", true, sess_ch1, "m_prog_1"),
        (&ch2, "Other", false, sess_ch2, "m_prog_2"),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.clone(),
                room_id: room_id.clone(),
                name: name.into(),
                description: String::new(),
                working_path: ws_path.clone(),
                is_default,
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
                &room_id,
                cid,
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some(sid.into()),
                    group_id: None,
                    name: name.into(),
                    initials: "A".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: String::new(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    // Seed an active running turn in ch1 AND in unrelated ch2 BEFORE WS connects.
    let started_at = "2027-01-02T14:24:41.000Z";
    hub.append_event(
        sess_ch1,
        TerminalActivityEvent::TurnStarted {
            seq: 0,
            ts: started_at.into(),
            turn_id: "acp-turn-1".into(),
            prompt: Some("analyze".into()),
            has_images: None,
        },
    );
    hub.append_event(
        sess_ch1,
        TerminalActivityEvent::ReasoningDelta {
            seq: 0,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            item_id: "r1".into(),
            delta: "thinking".into(),
        },
    );
    hub.append_event(
        sess_ch2,
        TerminalActivityEvent::TurnStarted {
            seq: 0,
            ts: started_at.into(),
            turn_id: "other-turn-1".into(),
            prompt: Some("unrelated".into()),
            has_images: None,
        },
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_app = app.clone();
    let server = tokio::spawn(async move {
        axum::serve(listener, server_app).await.unwrap();
    });

    let mut ws = connect_ws(
        addr,
        &format!("/api/channel/{ch1}/event/stream?after_event_id=0"),
    )
    .await;

    // 1. Initial DB events frame arrives first.
    let initial = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert_eq!(initial["events"].as_array().unwrap().len(), 0);

    // 2. Hydration frame immediately follows for ch1's already-running agent (and NOT ch2's).
    let hydrated = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert_eq!(hydrated["type"], "member_activity_progress");
    assert_eq!(hydrated["channelId"], ch1);
    assert_eq!(hydrated["sessionId"], sess_ch1);
    assert_eq!(hydrated["turnId"], "acp-turn-1");
    assert_eq!(hydrated["stepCount"], 1);
    assert_eq!(hydrated["startedAt"], started_at);
    assert_eq!(hydrated["isRunning"], true);

    // 3. Unrelated session progress is filtered out; ch1 live step increments stream immediately.
    hub.append_event(
        sess_ch2,
        TerminalActivityEvent::StepStarted {
            seq: 0,
            ts: String::new(),
            turn_id: "other-turn-1".into(),
            item_id: "other-step".into(),
            kind: TerminalStepKind::Command,
            title: "ignored".into(),
            server: None,
            tool: None,
            input: None,
            conflua_summary: None,
        },
    );
    hub.append_event(
        sess_ch1,
        TerminalActivityEvent::StepStarted {
            seq: 0,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            item_id: "cmd-1".into(),
            kind: TerminalStepKind::Command,
            title: "cargo test".into(),
            server: None,
            tool: None,
            input: None,
            conflua_summary: None,
        },
    );
    let step_frame = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert_eq!(step_frame["type"], "member_activity_progress");
    assert_eq!(step_frame["sessionId"], sess_ch1);
    assert_eq!(step_frame["stepCount"], 2);
    assert_eq!(step_frame["isRunning"], true);

    // 4. Self-publish step does not increment; TurnFinished closes the running indicator.
    hub.append_event(
        sess_ch1,
        TerminalActivityEvent::StepStarted {
            seq: 0,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            item_id: "mcp-pub".into(),
            kind: TerminalStepKind::Mcp,
            title: "conflua.message_publish".into(),
            server: Some("conflua".into()),
            tool: Some("message_publish".into()),
            input: None,
            conflua_summary: Some(ConfluaMcpSummary {
                tool: "message_publish".into(),
                category: ConfluaMcpCategory::Message,
                action_key: "message_publish".into(),
                fields: BTreeMap::new(),
            }),
        },
    );
    hub.append_event(
        sess_ch1,
        TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(250),
        },
    );
    let finished_frame = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert_eq!(finished_frame["type"], "member_activity_progress");
    assert_eq!(finished_frame["sessionId"], sess_ch1);
    assert_eq!(finished_frame["turnId"], "acp-turn-1");
    assert_eq!(finished_frame["stepCount"], 2);
    assert_eq!(finished_frame["isRunning"], false);

    // 5. Dynamically adding an Agent member to ch1 refreshes tracked sessions on channel event.
    storage
        .insert_member(
            &room_id,
            &ch1,
            &Member {
                id: "m_prog_dyn".into(),
                kind: MemberKind::Agent,
                session_id: Some(sess_dynamic.into()),
                group_id: None,
                name: "Dynamic Agent".into(),
                initials: "D".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: String::new(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .append_room_event(&room_id, &ch1, "member", "m_prog_dyn", None)
        .await
        .unwrap();
    let member_ev = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert!(member_ev["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|ev| ev["kind"] == "member" && ev["entityId"] == "m_prog_dyn"));

    hub.append_event(
        sess_dynamic,
        TerminalActivityEvent::TurnStarted {
            seq: 0,
            ts: started_at.into(),
            turn_id: "dyn-turn-1".into(),
            prompt: Some("dynamic".into()),
            has_images: None,
        },
    );
    let dyn_frame = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
    assert_eq!(dyn_frame["type"], "member_activity_progress");
    assert_eq!(dyn_frame["channelId"], ch1);
    assert_eq!(dyn_frame["sessionId"], sess_dynamic);
    assert_eq!(dyn_frame["turnId"], "dyn-turn-1");
    assert_eq!(dyn_frame["stepCount"], 0);
    assert_eq!(dyn_frame["isRunning"], true);

    drop(ws);
    server.abort();
    storage.pool().close().await;
}
