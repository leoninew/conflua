use crate::state::AppState;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{DeliveryStatus, MemberKind, Message};
use conflua_storage::MessageFilter;
use serde_json::{json, Value};
use uuid::Uuid;

use super::publish::{publish_internal, PublishMessageBody};

/// Trim an ascending message window fetched with `limit + 1` while preserving chronological order.
fn paginate_ascending_window(rows: &mut Vec<Message>, limit: usize) -> (bool, Option<i64>) {
    let has_more = rows.len() > limit;
    if has_more {
        let excess = rows.len() - limit;
        rows.drain(..excess);
    }
    let next_before_seq = rows.first().map(|m| m.seq);
    (has_more, next_before_seq)
}

fn stub_message(seq: i64) -> Message {
    Message {
        id: format!("msg-{seq}"),
        publication_id: None,
        seq,
        sender_id: "sender".to_string(),
        sender_name: "sender".to_string(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: format!("body-{seq}"),
        capabilities: Vec::new(),
        mentioned_member_ids: Vec::new(),
        mentioned_group_ids: Vec::new(),
        group_mentions: Vec::new(),
        recipient_ids: Vec::new(),
        reply_to_message_id: None,
        created_at: Utc::now(),
        deliveries: Vec::new(),
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    }
}

#[test]
fn paginate_ascending_window_keeps_chronological_order_and_cursor() {
    let mut rows = vec![stub_message(1), stub_message(2), stub_message(3)];
    let (has_more, next_before_seq) = paginate_ascending_window(&mut rows, 2);
    assert!(has_more);
    assert_eq!(next_before_seq, Some(2));
    let seqs: Vec<i64> = rows.iter().map(|m| m.seq).collect();
    assert_eq!(seqs, vec![2, 3]);

    let mut exact = vec![stub_message(1), stub_message(2)];
    let (has_more_exact, next_exact) = paginate_ascending_window(&mut exact, 2);
    assert!(!has_more_exact);
    assert_eq!(next_exact, Some(1));
    assert_eq!(exact.iter().map(|m| m.seq).collect::<Vec<_>>(), vec![1, 2]);
}

#[tokio::test]
async fn concurrent_publish_assigns_unique_contiguous_seqs() {
    use conflua_domain::models::{Channel, ChannelStatus, Member, Presence, Room, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("concurrent.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 8).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    let room = Room {
        id: "r1".into(),
        name: "room".into(),
        workspace_path: dir.path().to_string_lossy().to_string(),
        raw_workspace_path: dir.path().to_string_lossy().to_string(),
        description: String::new(),
        created_at: Some(now),
        archived_at: None,
        repository_key: None,
        room_kind: conflua_domain::models::RoomKind::Project,
    };
    storage.insert_room(&room).await.unwrap();
    let ch = Channel {
        id: "c1".into(),
        room_id: "r1".into(),
        name: "general".into(),
        description: String::new(),
        working_path: room.workspace_path.clone(),
        is_default: true,
        status: ChannelStatus::Active,
        workspace_kind: WorkspaceKind::Existing,
        branch: None,
        base_branch: None,
        base_commit: None,
        created_at: Some(now),
        archived_at: None,
    };
    storage.insert_channel(&ch).await.unwrap();
    let human = Member {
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
    };
    let session = conflua_domain::models::Session {
        id: "sess-a1".into(),
        name: "bot session".into(),
        provider: "codex".into(),
        runtime: "codex".into(),
        presence: Presence::Available,
        model: None,
        reasoning_effort: None,
        observed_at: Some(now),
        can_rename: false,
    };
    storage.upsert_session("r1", &session).await.unwrap();
    let unbound_agent = Member {
        id: "a_unbound".into(),
        kind: MemberKind::Agent,
        session_id: None,
        group_id: None,
        name: "unbound".into(),
        initials: "u".into(),
        presence: Presence::Available,
        activity: "idle".into(),
        activity_source: "member".into(),
        observed_at: Some(now),
        deleted_at: None,
        hosting_mode: conflua_domain::models::HostingMode::Managed,
        last_external_seen_at: None,
    };
    let agent = Member {
        id: "a1".into(),
        kind: MemberKind::Agent,
        session_id: Some("sess-a1".into()),
        group_id: None,
        name: "bot".into(),
        initials: "b".into(),
        presence: Presence::Available,
        activity: "idle".into(),
        activity_source: "member".into(),
        observed_at: Some(now),
        deleted_at: None,
        hosting_mode: conflua_domain::models::HostingMode::Managed,
        last_external_seen_at: None,
    };
    storage.insert_member("r1", "c1", &human).await.unwrap();
    storage
        .insert_member("r1", "c1", &unbound_agent)
        .await
        .unwrap();
    storage.insert_member("r1", "c1", &agent).await.unwrap();

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();

    // Mentioning only an unbound agent must return 422 no_recipients.
    let err = publish_internal(
        state.clone(),
        "c1".into(),
        None,
        PublishMessageBody {
            publication_id: "pub-unbound".into(),
            content: "should fail".into(),
            mentioned_member_ids: vec!["a_unbound".into()],
            mentioned_group_ids: Vec::new(),
            reply_to_message_id: None,
            reply_to_message_seq: None,
            source_channel_id: None,
            capabilities: Vec::new(),
        },
        HeaderMap::new(),
        "req-unbound".into(),
    )
    .await
    .expect_err("unbound agent must fail with no_recipients");
    assert_eq!(err.domain.code, "no_recipients");
    assert_eq!(
        err.into_response().status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let mut handles = Vec::new();
    for i in 0..16 {
        let st = state.clone();
        handles.push(tokio::spawn(async move {
            let body = PublishMessageBody {
                publication_id: format!("pub-{i}"),
                content: format!("msg-{i}"),
                mentioned_member_ids: vec!["a1".into()],
                mentioned_group_ids: Vec::new(),
                reply_to_message_id: None,
                reply_to_message_seq: None,
                source_channel_id: None,
                capabilities: Vec::new(),
            };
            publish_internal(
                st,
                "c1".into(),
                None,
                body,
                HeaderMap::new(),
                format!("req-{i}"),
            )
            .await
        }));
    }
    for h in handles {
        let resp = h.await.unwrap().expect("publish must succeed");
        assert_eq!(resp.status(), StatusCode::CREATED);
    }

    let rows = storage
        .select_message_window(
            "r1",
            "c1",
            &MessageFilter {
                limit: 50,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let seqs: Vec<i64> = rows.iter().map(|m| m.seq).collect();
    let expected: Vec<i64> = (1..=16).collect();
    assert_eq!(seqs, expected);

    // Concurrent duplicate publication_id returns 1x 201 Created and (N-1)x 200 OK
    // with a single persisted message & matching message+delivery room_events.
    let mut dup_handles = Vec::new();
    for i in 0..8 {
        let st = state.clone();
        dup_handles.push(tokio::spawn(async move {
            let body = PublishMessageBody {
                publication_id: "pub-idempotent".into(),
                content: "dedup body".into(),
                mentioned_member_ids: vec!["a1".into()],
                mentioned_group_ids: Vec::new(),
                reply_to_message_id: None,
                reply_to_message_seq: None,
                source_channel_id: None,
                capabilities: Vec::new(),
            };
            publish_internal(
                st,
                "c1".into(),
                None,
                body,
                HeaderMap::new(),
                format!("req-dup-{i}"),
            )
            .await
        }));
    }
    let mut created_cnt = 0usize;
    let mut ok_cnt = 0usize;
    for h in dup_handles {
        let resp = h.await.unwrap().expect("duplicate publish must succeed");
        match resp.status() {
            StatusCode::CREATED => created_cnt += 1,
            StatusCode::OK => ok_cnt += 1,
            other => panic!("unexpected status {other}"),
        }
    }
    assert_eq!(created_cnt, 1);
    assert_eq!(ok_cnt, 7);
    assert_eq!(storage.count_messages("r1", "c1").await.unwrap(), 17);
    let all_events = storage
        .list_room_events_after("r1", "c1", 0, 100)
        .await
        .unwrap();
    assert_eq!(
        all_events.iter().filter(|e| e.kind == "message").count(),
        17
    );
    assert_eq!(
        all_events.iter().filter(|e| e.kind == "delivery").count(),
        17
    );
}

#[tokio::test]
async fn queue_clear_cancels_unfinished_deliveries_and_returns_cleared_message_queue() {
    use axum::body::Body;
    use axum::http::Request;
    use conflua_domain::models::{
        Channel, ChannelStatus, Member, Presence, Room, Session, WorkspaceKind,
    };
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;
    use tower::ServiceExt;

    let dir = tempdir().unwrap();
    let db = dir.path().join("qclear_http.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room".into(),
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
            id: "c1".into(),
            room_id: "r1".into(),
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
        .upsert_session(
            "r1",
            &Session {
                id: "s1".into(),
                name: "bot".into(),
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
        .insert_member(
            "r1",
            "c1",
            &Member {
                id: "a1".into(),
                kind: MemberKind::Agent,
                session_id: Some("s1".into()),
                group_id: None,
                name: "bot".into(),
                initials: "BO".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();
    let _ = publish_internal(
        state.clone(),
        "c1".into(),
        None,
        PublishMessageBody {
            publication_id: "pub-q1".into(),
            content: "queued work".into(),
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            reply_to_message_id: None,
            reply_to_message_seq: None,
            source_channel_id: None,
            capabilities: vec![],
        },
        HeaderMap::new(),
        "req-q1".into(),
    )
    .await
    .unwrap();

    let app = crate::build_app(state);
    // Clear with default clear_codex=false
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/channel/c1/queue?member_id=a1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(body["removedMessages"], 1);
    assert!(body.get("codexQueue").is_none());

    // Clear again with clear_codex=true returns codexQueue object
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/channel/c1/queue?clear_codex=true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(body["removedMessages"], 0);
    assert!(body["codexQueue"].is_object());
    assert_eq!(storage.count_messages("r1", "c1").await.unwrap(), 1);
}

#[tokio::test]
async fn phase3_http_message_updates_search_delete_publication_and_queue_contracts() {
    use axum::body::Body;
    use axum::http::Request;
    use conflua_domain::models::{
        Channel, ChannelStatus, Member, MemberGroup, Presence, Room, Session, WorkspaceKind,
    };
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;
    use tower::ServiceExt;

    let dir = tempdir().unwrap();
    let db = dir.path().join("phase3_http.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room".into(),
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
            id: "c1".into(),
            room_id: "r1".into(),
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
            id: "g1".into(),
            room_id: "r1".into(),
            channel_id: "c1".into(),
            name: "Backend".into(),
            parent_group_id: None,
            deleted_at: None,
        })
        .await
        .unwrap();
    storage
        .upsert_session(
            "r1",
            &Session {
                id: "s1".into(),
                name: "bot1".into(),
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
            "r1",
            "c1",
            &Member {
                id: "u1".into(),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "Alice".into(),
                initials: "A".into(),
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
        .insert_member(
            "r1",
            "c1",
            &Member {
                id: "a1".into(),
                kind: MemberKind::Agent,
                session_id: Some("s1".into()),
                group_id: Some("g1".into()),
                name: "Bot1".into(),
                initials: "B1".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();
    let app = crate::build_app(state);

    let req_json = |method: &str, uri: &str, body: Option<Value>| {
        let mut builder = Request::builder().method(method).uri(uri);
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        builder
            .body(match body {
                Some(v) => Body::from(v.to_string()),
                None => Body::empty(),
            })
            .unwrap()
    };

    // Publish 3 messages
    let resp1 = app
        .clone()
        .oneshot(req_json(
            "POST",
            "/api/channel/c1/message",
            Some(json!({
                "publicationId": "p-1",
                "content": "Alpha 50%_test ```py\nprint(1)\n```",
                "mentionedMemberIds": ["a1"],
            })),
        ))
        .await
        .unwrap();
    assert_eq!(resp1.status(), StatusCode::CREATED);
    let m1: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp1.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let m1_id = m1["id"].as_str().unwrap().to_string();

    // Replay with different content -> 409 publication_id_conflict
    let conflict = app
        .clone()
        .oneshot(req_json(
            "POST",
            "/api/channel/c1/message",
            Some(json!({
                "publicationId": "p-1",
                "content": "Changed content",
                "mentionedMemberIds": ["a1"],
            })),
        ))
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    let conflict_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(conflict.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(conflict_body["code"], "publication_id_conflict");

    let resp2 = app
        .clone()
        .oneshot(req_json(
            "POST",
            "/api/channel/c1/message",
            Some(json!({
                "publicationId": "p-2",
                "content": "Beta ![shot](/img/1.png)",
                "mentionedGroupIds": ["g1"],
                "replyToMessageSeq": 1,
            })),
        ))
        .await
        .unwrap();
    assert_eq!(resp2.status(), StatusCode::CREATED);
    let m2: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp2.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let m2_id = m2["id"].as_str().unwrap().to_string();

    // POST /message/updates returns bare JSON array, not {"messages": [...]}
    let upd = app
        .clone()
        .oneshot(req_json(
            "POST",
            "/api/channel/c1/message/updates",
            Some(json!({
                "messageIds": [m2_id, m1_id],
                "retainedIds": [m2_id],
                "keyword": "50%_",
            })),
        ))
        .await
        .unwrap();
    assert_eq!(upd.status(), StatusCode::OK);
    let upd_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(upd.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(upd_body.is_array());
    let arr = upd_body.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["seq"], 1);
    assert_eq!(arr[1]["seq"], 2);

    // GET /message with structured filters + around_seq
    let search = app
        .clone()
        .oneshot(req_json(
            "GET",
            "/api/channel/c1/message?group_name=backend&has_image=true&has_reply=true",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(search.status(), StatusCode::OK);
    let search_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(search.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(search_body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(search_body["messages"][0]["seq"], 2);

    // Mutually exclusive cursors -> 422 validation_error
    let bad_cursor = app
        .clone()
        .oneshot(req_json(
            "GET",
            "/api/channel/c1/message?before_seq=2&around_seq=1",
            None,
        ))
        .await
        .unwrap();
    assert_eq!(bad_cursor.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // GET /queue pagination & totalMessages
    let q_resp = app
        .clone()
        .oneshot(req_json("GET", "/api/channel/c1/queue?limit=1", None))
        .await
        .unwrap();
    assert_eq!(q_resp.status(), StatusCode::OK);
    let q_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(q_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(q_body["totalMessages"], 2);
    assert_eq!(q_body["hasMore"], true);
    assert_eq!(q_body["nextBeforeSeq"], 2);
    assert_eq!(q_body["messages"][0]["seq"], 2);

    // DELETE /message/{id} -> 204 No Content, then publication_cleared on replay & 404 on GET publication
    let del = app
        .clone()
        .oneshot(req_json(
            "DELETE",
            &format!("/api/channel/c1/message/{m1_id}"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(del.status(), StatusCode::NO_CONTENT);

    let cleared_pub = app
        .clone()
        .oneshot(req_json(
            "POST",
            "/api/channel/c1/message",
            Some(json!({
                "publicationId": "p-1",
                "content": "Alpha 50%_test ```py\nprint(1)\n```",
                "mentionedMemberIds": ["a1"],
            })),
        ))
        .await
        .unwrap();
    assert_eq!(cleared_pub.status(), StatusCode::CONFLICT);
    let cleared_body: Value = serde_json::from_slice(
        &axum::body::to_bytes(cleared_pub.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(cleared_body["code"], "publication_cleared");

    let get_pub = app
        .clone()
        .oneshot(req_json("GET", "/api/channel/c1/publication/p-1", None))
        .await
        .unwrap();
    assert_eq!(get_pub.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn w4_parity_image_paths_caller_guard_publish_validations_and_codex_queue_clear() {
    use axum::body::Body;
    use axum::http::Request;
    use conflua_domain::models::{
        Channel, ChannelStatus, Member, MemberGroup, Presence, Room, Session, WorkspaceKind,
    };
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use std::sync::{Arc, Mutex};
    use tempfile::tempdir;
    use tower::ServiceExt;

    struct MockCodexAdapter {
        calls: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl crate::ports::RuntimeAdapterPort for MockCodexAdapter {
        fn list_models<'a>(
            &'a self,
            _: &'a str,
            _: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({"models": []})) })
        }
        fn list_sessions<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }
        fn create_session<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: Option<&'a str>,
            _: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Err(DomainError::unavailable("runtime_unavailable", "no")) })
        }
        fn resume_session<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn interrupt_session<'a>(
            &'a self,
            _: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn close_session<'a>(
            &'a self,
            _: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn update_session_model<'a>(
            &'a self,
            _: &'a str,
            _: Option<&'a str>,
            _: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }
        fn list_member_mcp<'a>(
            &'a self,
            _: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({"servers": []})) })
        }
        fn list_channel_skills<'a>(
            &'a self,
            _: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({"skills": []})) })
        }
        fn apply_codex_proxy<'a>(&'a self) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
            Box::pin(async { Ok(()) })
        }
        fn delete_codex_queued_submission<'a>(
            &'a self,
            session_id: &'a str,
            submission_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            self.calls
                .lock()
                .unwrap()
                .push((session_id.to_string(), submission_id.to_string()));
            let sub = submission_id.to_string();
            Box::pin(async move {
                match sub.as_str() {
                    "sub-ok" => Ok(json!({"deleted": true})),
                    "sub-miss" => Ok(json!({"deleted": false})),
                    "sub-rej" => Err(DomainError::conflict("queue_rejected", "rejected")),
                    _ => Err(DomainError::unavailable("codex_daemon_unavailable", "down")),
                }
            })
        }
    }

    let dir = tempdir().unwrap();
    let db = dir.path().join("w4_messages.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();
    let room_id = "0SNR3A7P40ER1";
    let ch_id = "0SNR3A7P40EW8";

    storage
        .insert_room(&Room {
            id: room_id.into(),
            name: "room".into(),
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
            id: "g1".into(),
            room_id: room_id.into(),
            channel_id: ch_id.into(),
            name: "Core".into(),
            parent_group_id: None,
            deleted_at: None,
        })
        .await
        .unwrap();
    storage
        .upsert_session(
            room_id,
            &Session {
                id: "sess-a1".into(),
                name: "bot".into(),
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
            room_id,
            ch_id,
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
        .insert_member(
            room_id,
            ch_id,
            &Member {
                id: "a1".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-a1".into()),
                group_id: Some("g1".into()),
                name: "Bot1".into(),
                initials: "B1".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let mock_calls = Arc::new(Mutex::new(Vec::new()));
    let state = AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(Arc::new(MockCodexAdapter {
        calls: mock_calls.clone(),
    }));

    // Store a managed PNG image for P0-1 projection tests.
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let stored_img = state
        .images
        .for_channel(ch_id)
        .unwrap()
        .save(room_id, png_1x1)
        .unwrap();
    let img_url = format!("/api/channel/{ch_id}/image/{}", stored_img.id);
    let expected_local_path = state
        .images
        .for_channel(ch_id)
        .unwrap()
        .read(room_id, &stored_img.id)
        .unwrap()
        .path
        .replace('\\', "/");

    let app = crate::build_app(state);

    let send = |method: &str, uri: &str, body: Option<Value>, extra_headers: &[(&str, &str)]| {
        let app = app.clone();
        let method = method.to_string();
        let uri = uri.to_string();
        let extra: Vec<(String, String)> = extra_headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        async move {
            let mut builder = Request::builder().method(method.as_str()).uri(&uri);
            if body.is_some() {
                builder = builder.header("content-type", "application/json");
            }
            for (k, v) in extra {
                builder = builder.header(k.as_str(), v.as_str());
            }
            let resp = app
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
                serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                    panic!(
                        "expected JSON for {uri}, got {:?}",
                        String::from_utf8_lossy(&bytes)
                    )
                })
            };
            (st, val)
        }
    };

    // P0-2: unjoined session rejected on collaborative endpoints, allowed on 4 read-only endpoints.
    for (method, uri, body) in [
        (
            "POST",
            format!("/api/channel/{ch_id}/message"),
            Some(
                json!({"publicationId": "p_unjoined", "content": "hi", "mentionedMemberIds": ["a1"]}),
            ),
        ),
        ("GET", format!("/api/channel/{ch_id}/queue"), None),
        ("DELETE", format!("/api/channel/{ch_id}/queue"), None),
        (
            "GET",
            format!("/api/channel/{ch_id}/publication/p_none"),
            None,
        ),
    ] {
        let (st, val) = send(
            method,
            &uri,
            body,
            &[("X-Conflua-Session-Id", "sess-unknown")],
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{method} {uri}");
        assert_eq!(val["code"], "session_not_joined");
    }
    let (st_ro, _) = send(
        "GET",
        &format!("/api/channel/{ch_id}/message"),
        None,
        &[("X-Conflua-Session-Id", "sess-unknown")],
    )
    .await;
    assert_eq!(st_ro, StatusCode::OK);

    // P1-1 / P1-2 / P1-3 / P1-4 publish validations
    // Unknown field -> 422
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"publicationId": "p_extra", "content": "hi", "mentionedMemberIds": ["a1"], "extra": 1})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "validation_error");

    // Missing publicationId -> 422
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"content": "hi", "mentionedMemberIds": ["a1"]})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "validation_error");

    // Invalid publicationId characters -> 422
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"publicationId": "bad pub!", "content": "hi", "mentionedMemberIds": ["a1"]})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "validation_error");

    // Content too long -> 422 message_too_long
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"publicationId": "p_long", "content": "a".repeat(6001), "mentionedMemberIds": ["a1"]})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "message_too_long");

    // Human self-mention -> 422 self_recipient_forbidden
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(
            json!({"publicationId": "p_self", "content": "hi", "mentionedMemberIds": ["u1", "a1"]}),
        ),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "self_recipient_forbidden");

    // Non-existent mentioned member -> 422 message_member_not_found
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"publicationId": "p_nomem", "content": "hi", "mentionedMemberIds": ["ghost"]})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "message_member_not_found");

    // Non-existent mentioned group -> 404 member_group_not_found
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"publicationId": "p_nogrp", "content": "hi", "mentionedGroupIds": ["ghost-grp"]})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(val["code"], "member_group_not_found");

    // Agent mentioning only self -> 422 no_other_recipients
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/member/a1/message"),
        Some(
            json!({"publicationId": "p_agent_self", "content": "hi", "mentionedMemberIds": ["a1"]}),
        ),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "no_other_recipients");

    // Non-existent reply_to_message_seq / reply_to_message_id -> 422 reply_message_not_found
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"publicationId": "p_rseq", "content": "hi", "mentionedMemberIds": ["a1"], "replyToMessageSeq": 999})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "reply_message_not_found");

    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"publicationId": "p_rid", "content": "hi", "mentionedMemberIds": ["a1"], "replyToMessageId": "nonexistent"})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "reply_message_not_found");

    // Unmatched inline skill -> 422 validation_error
    let (st, val) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({"publicationId": "p_skill_bad", "content": "Run [Deploy](skill:deploy_v1)", "mentionedMemberIds": ["a1"]})),
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "validation_error");

    // Invalid X-Conflua-Image-Paths -> 422 validation_error
    let (st, val) = send(
        "GET",
        &format!("/api/channel/{ch_id}/message"),
        None,
        &[("X-Conflua-Image-Paths", "bogus")],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(val["code"], "validation_error");

    // Valid publish with snake_case body, duplicate capabilities, inline skill, and managed image + X-Conflua-Image-Paths: local
    let (st, created) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({
            "publication_id": "p_img_ok",
            "content": format!("Check ![pic]({img_url}) and [Deploy](skill:deploy_v1) and `![code]({img_url})`"),
            "mentioned_member_ids": ["a1"],
            "capabilities": [
                {"type": "skill", "id": "deploy_v1", "name": "  Deploy  "},
                {"type": "skill", "id": "deploy_v1", "name": "Dup"}
            ]
        })),
        &[("X-Conflua-Image-Paths", "local")],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(created["capabilities"].as_array().unwrap().len(), 1);
    assert_eq!(created["capabilities"][0]["name"], "Deploy");
    assert!(created["content"]
        .as_str()
        .unwrap()
        .contains(&format!("![pic]({expected_local_path})")));
    assert!(created["content"]
        .as_str()
        .unwrap()
        .contains(&format!("`![code]({img_url})`")));
    // clientMessageId is UUIDv4
    let cmid = created["deliveries"][0]["clientMessageId"]
        .as_str()
        .unwrap();
    assert!(Uuid::parse_str(cmid).is_ok());

    let msg_id = created["id"].as_str().unwrap().to_string();

    // Check local image projection on GET /message, /message/by-seq/1, /message/{id}, /publication/{pub_id}, /queue, POST /message/updates (snake_case)
    for uri in [
        format!("/api/channel/{ch_id}/message/by-seq/1"),
        format!("/api/channel/{ch_id}/message/{msg_id}"),
        format!("/api/channel/{ch_id}/publication/p_img_ok"),
    ] {
        let (st, v) = send("GET", &uri, None, &[("X-Conflua-Image-Paths", "local")]).await;
        assert_eq!(st, StatusCode::OK, "{uri}");
        assert!(v["content"]
            .as_str()
            .unwrap()
            .contains(&format!("![pic]({expected_local_path})")));
    }

    let (st, upd) = send(
        "POST",
        &format!("/api/channel/{ch_id}/message/updates"),
        Some(json!({"message_ids": [msg_id]})),
        &[("X-Conflua-Image-Paths", "local")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(upd[0]["content"]
        .as_str()
        .unwrap()
        .contains(&format!("![pic]({expected_local_path})")));

    let (st, q) = send(
        "GET",
        &format!("/api/channel/{ch_id}/queue"),
        None,
        &[("X-Conflua-Image-Paths", "local")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(q["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains(&format!("![pic]({expected_local_path})")));

    // P1-8: by-seq/0 and by-seq/abc -> 422 validation_error; DELETE /queue unknown param -> 422
    for bad_uri in [
        format!("/api/channel/{ch_id}/message/by-seq/0"),
        format!("/api/channel/{ch_id}/message/by-seq/abc"),
    ] {
        let (st, v) = send("GET", &bad_uri, None, &[]).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{bad_uri}");
        assert_eq!(v["code"], "validation_error");
    }
    let (st, v) = send(
        "DELETE",
        &format!("/api/channel/{ch_id}/queue?unknown=1"),
        None,
        &[],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["code"], "validation_error");

    // P1-6: DELETE /queue?clear_codex=true delegates to runtime_adapter.delete_codex_queued_submission
    let mut msg_loaded = storage
        .find_message(room_id, ch_id, &msg_id)
        .await
        .unwrap()
        .unwrap();
    let mut d = msg_loaded.deliveries.remove(0);
    d.status = DeliveryStatus::Queued;
    d.queued_submission_id = Some("sub-ok".into());
    d.queued_at = Some(Utc::now());
    storage.update_delivery(room_id, ch_id, &d).await.unwrap();

    let (st, q_clear) = send(
        "DELETE",
        &format!("/api/channel/{ch_id}/queue?clear_codex=1"),
        None,
        &[("X-Conflua-Session-Id", "sess-a1")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(q_clear["removedMessages"], 1);
    assert_eq!(q_clear["codexQueue"]["deleted"], 1);
    assert_eq!(
        *mock_calls.lock().unwrap(),
        vec![("sess-a1".to_string(), "sub-ok".to_string())]
    );
}

#[tokio::test]
async fn external_member_publish_pull_inbox_and_ack_contract() {
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use conflua_domain::models::{
        Channel, ChannelStatus, HostingMode, Member, Presence, Room, Session, WorkspaceKind,
    };
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tempfile::tempdir;
    use tower::ServiceExt as _;

    use crate::ports::{NoopRuntimeAdapterPort, RuntimeAdapterPort};
    use crate::{build_app, AppConfig};

    struct WakeCountingAdapter {
        wakes: Arc<AtomicUsize>,
    }
    impl RuntimeAdapterPort for WakeCountingAdapter {
        fn wake_dispatcher(&self) {
            self.wakes.fetch_add(1, Ordering::SeqCst);
        }
        fn list_models<'a>(
            &'a self,
            runtime: &'a str,
            session_id: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_models(runtime, session_id)
        }
        fn list_sessions<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_sessions(runtime, cwd)
        }
        fn create_session<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
            model: Option<&'a str>,
            effort: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
        }
        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.resume_session(session_id, cwd)
        }
        fn interrupt_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.interrupt_session(session_id)
        }
        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.close_session(session_id)
        }
        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            model: Option<&'a str>,
            reasoning_effort: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
        }
        fn list_member_mcp<'a>(
            &'a self,
            session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_member_mcp(session_id)
        }
        fn list_channel_skills<'a>(
            &'a self,
            cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_channel_skills(cwd)
        }
        fn apply_codex_proxy<'a>(&'a self) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
            NoopRuntimeAdapterPort.apply_codex_proxy()
        }
    }

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("inbox.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 8).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    let room_id = "0SNR3A7P40ER9";
    let ch_id = "0SNR3A7P40EW9";
    let room = Room {
        id: room_id.into(),
        name: "room".into(),
        workspace_path: dir.path().to_string_lossy().to_string(),
        raw_workspace_path: dir.path().to_string_lossy().to_string(),
        description: String::new(),
        created_at: Some(now),
        archived_at: None,
        repository_key: None,
        room_kind: conflua_domain::models::RoomKind::Project,
    };
    storage.insert_room(&room).await.unwrap();
    let ch = Channel {
        id: ch_id.into(),
        room_id: room_id.into(),
        name: "general".into(),
        description: String::new(),
        working_path: room.workspace_path.clone(),
        is_default: true,
        status: ChannelStatus::Active,
        workspace_kind: WorkspaceKind::Existing,
        branch: None,
        base_branch: None,
        base_commit: None,
        created_at: Some(now),
        archived_at: None,
    };
    storage.insert_channel(&ch).await.unwrap();

    let lead_sid = "0194f1c1-1111-7000-8000-000000000010";
    let worker_sid = "0194f1c1-1111-7000-8000-000000000011";
    for (sid, name) in [(lead_sid, "lead-sess"), (worker_sid, "worker-sess")] {
        storage
            .upsert_session(
                room_id,
                &Session {
                    id: sid.into(),
                    name: name.into(),
                    provider: "claude".into(),
                    runtime: "claude".into(),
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
            room_id,
            ch_id,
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
                hosting_mode: HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member(
            room_id,
            ch_id,
            &Member {
                id: "m_lead".into(),
                kind: MemberKind::Agent,
                session_id: Some(lead_sid.into()),
                group_id: None,
                name: "lead".into(),
                initials: "LE".into(),
                presence: Presence::Available,
                activity: "外部会话".into(),
                activity_source: "claude".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: HostingMode::External,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    storage
        .insert_member(
            room_id,
            ch_id,
            &Member {
                id: "m_worker".into(),
                kind: MemberKind::Agent,
                session_id: Some(worker_sid.into()),
                group_id: None,
                name: "worker".into(),
                initials: "WO".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "claude".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let wakes = Arc::new(AtomicUsize::new(0));
    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap()
    .with_runtime_adapter(Arc::new(WakeCountingAdapter {
        wakes: Arc::clone(&wakes),
    }));
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let stored_img = state
        .images
        .for_channel(ch_id)
        .unwrap()
        .save(room_id, png_1x1)
        .unwrap();
    let expected_local_path = stored_img.path.replace('\\', "/");
    let app = build_app(state.clone());

    let send = |method: &'static str, uri: &str, body: Option<Value>, headers: &[(&str, &str)]| {
        let app = app.clone();
        let uri = uri.to_string();
        let hdrs: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        async move {
            let mut req = Request::builder().method(method).uri(&uri);
            for (k, v) in hdrs {
                req = req.header(&k, &v);
            }
            let raw = match body {
                Some(v) => {
                    req = req.header("content-type", "application/json");
                    Body::from(serde_json::to_vec(&v).unwrap())
                }
                None => Body::empty(),
            };
            let resp = app.oneshot(req.body(raw).unwrap()).await.unwrap();
            let st = resp.status();
            let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
            let val = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
            (st, val)
        }
    };

    // 1. Worker publishes to external lead -> Pull/Queued delivery, zero dispatcher wake.
    let img_url = format!("/api/channel/{ch_id}/image/{}", stored_img.id);
    let (st, pub_res) = send(
        "POST",
        &format!("/api/channel/{ch_id}/member/m_worker/message"),
        Some(json!({
            "publicationId": "pub-ext-1",
            "content": format!("done ![shot]({img_url})"),
            "mentionedMemberIds": ["m_lead"],
        })),
        &[("X-Conflua-Session-Id", worker_sid)],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
    assert_eq!(pub_res["deliveries"][0]["deliveryMode"], "pull");
    assert_eq!(pub_res["deliveries"][0]["status"], "queued");
    let did = pub_res["deliveries"][0]["id"].as_str().unwrap().to_string();

    // 2. Caller session mismatch -> 403 inbox_member_mismatch.
    let (st, err) = send(
        "GET",
        &format!("/api/channel/{ch_id}/member/m_lead/inbox"),
        None,
        &[("X-Conflua-Session-Id", worker_sid)],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "inbox_member_mismatch");

    // 3. Lead pulls inbox with X-Conflua-Image-Paths: local -> projects path and marks external seen.
    let (st, inbox) = send(
        "GET",
        &format!("/api/channel/{ch_id}/member/m_lead/inbox"),
        None,
        &[
            ("X-Conflua-Session-Id", lead_sid),
            ("X-Conflua-Image-Paths", "local"),
        ],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(inbox["channelId"], ch_id);
    assert_eq!(inbox["memberId"], "m_lead");
    assert_eq!(inbox["hasMore"], false);
    assert_eq!(inbox["items"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["items"][0]["deliveryId"], did);
    assert_eq!(inbox["items"][0]["status"], "queued");
    assert_eq!(inbox["items"][0]["deliveryMode"], "pull");
    assert!(inbox["items"][0]["message"]["content"]
        .as_str()
        .unwrap()
        .contains(&expected_local_path));
    assert!(state.external_sessions.is_recently_active(lead_sid));

    // 4. Empty ack -> 422 validation_error; valid ack -> 200 idempotent.
    let (st, err) = send(
        "POST",
        &format!("/api/channel/{ch_id}/member/m_lead/inbox/ack"),
        Some(json!({})),
        &[("X-Conflua-Session-Id", lead_sid)],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(err["code"], "validation_error");

    let (st, ack1) = send(
        "POST",
        &format!("/api/channel/{ch_id}/member/m_lead/inbox/ack"),
        Some(json!({ "deliveryIds": [did] })),
        &[("X-Conflua-Session-Id", lead_sid)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ack1["ackedCount"], 1);

    let (st, ack2) = send(
        "POST",
        &format!("/api/channel/{ch_id}/member/m_lead/inbox/ack"),
        Some(json!({ "delivery_ids": [did] })),
        &[("X-Conflua-Session-Id", lead_sid)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ack2["ackedCount"], 0);

    // 5. Archived channel allows GET /inbox?include_acked=true, rejects POST /inbox/ack with 409.
    let mut archived = ch.clone();
    archived.status = ChannelStatus::Archived;
    archived.archived_at = Some(Utc::now());
    storage.update_channel(&archived).await.unwrap();

    let (st, ro_inbox) = send(
        "GET",
        &format!("/api/channel/{ch_id}/member/m_lead/inbox?include_acked=true"),
        None,
        &[("X-Conflua-Session-Id", lead_sid)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ro_inbox["items"].as_array().unwrap().len(), 1);
    assert_eq!(ro_inbox["items"][0]["status"], "received");

    let (st, arch_err) = send(
        "POST",
        &format!("/api/channel/{ch_id}/member/m_lead/inbox/ack"),
        Some(json!({ "upToSeq": 1 })),
        &[("X-Conflua-Session-Id", lead_sid)],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(arch_err["code"], "channel_archived");
}

#[tokio::test]
async fn cross_channel_publish_publication_image_disambiguation_and_loop_guard() {
    use axum::body::{to_bytes, Body};
    use axum::http::{header, Request};
    use conflua_domain::models::{
        Channel, ChannelStatus, HostingMode, Member, MemberGroup, Presence, Room, Session,
        WorkspaceKind,
    };
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;
    use tower::ServiceExt as _;

    use crate::{build_app, AppConfig};
    use conflua_domain::tsid::new_tsid;

    let dir = tempdir().unwrap();
    let db = dir.path().join("cross_channel_http.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    let r1 = new_tsid();
    let r2 = new_tsid();
    let c1 = new_tsid();
    let c2 = new_tsid();
    let c3 = new_tsid();
    let c4 = new_tsid();
    let c5 = new_tsid();
    let c6 = new_tsid();
    let r2c1 = new_tsid();

    for (rid, ws) in [
        (r1.as_str(), dir.path().join("r1")),
        (r2.as_str(), dir.path().join("r2")),
    ] {
        let ws_str = ws.to_string_lossy().to_string();
        storage
            .insert_room(&Room {
                id: rid.into(),
                name: rid.into(),
                workspace_path: ws_str.clone(),
                raw_workspace_path: ws_str,
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
    }

    for (cid, rid, name, is_default, status, offset) in [
        (
            c1.as_str(),
            r1.as_str(),
            "main",
            true,
            ChannelStatus::Active,
            0,
        ),
        (
            c2.as_str(),
            r1.as_str(),
            "wt-b",
            false,
            ChannelStatus::Active,
            1,
        ),
        (
            c3.as_str(),
            r1.as_str(),
            "wt-c",
            false,
            ChannelStatus::Active,
            2,
        ),
        (
            c4.as_str(),
            r1.as_str(),
            "arch-ch",
            false,
            ChannelStatus::Archived,
            3,
        ),
        (
            c5.as_str(),
            r1.as_str(),
            "wt-target",
            false,
            ChannelStatus::Active,
            4,
        ),
        (
            c6.as_str(),
            r1.as_str(),
            "wt-upload",
            false,
            ChannelStatus::Active,
            5,
        ),
        (
            r2c1.as_str(),
            r2.as_str(),
            "other-main",
            true,
            ChannelStatus::Active,
            0,
        ),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: rid.into(),
                name: name.into(),
                description: String::new(),
                working_path: dir.path().join(name).to_string_lossy().to_string(),
                is_default,
                status,
                workspace_kind: if is_default {
                    WorkspaceKind::Existing
                } else {
                    WorkspaceKind::Worktree
                },
                branch: (!is_default).then(|| format!("conflua/{name}")),
                base_branch: None,
                base_commit: None,
                created_at: Some(now + chrono::Duration::seconds(offset)),
                archived_at: (status == ChannelStatus::Archived).then_some(now),
            })
            .await
            .unwrap();
    }

    let s_single = "00000000-0000-7000-8000-000000000001";
    let s_multi = "00000000-0000-7000-8000-000000000002";
    let s_target = "00000000-0000-7000-8000-000000000003";
    let s_other = "00000000-0000-7000-8000-000000000004";
    let s_arch = "00000000-0000-7000-8000-000000000005";

    for (rid, sid) in [
        (r1.as_str(), s_single),
        (r1.as_str(), s_multi),
        (r1.as_str(), s_target),
        (r1.as_str(), s_arch),
        (r2.as_str(), s_other),
    ] {
        storage
            .upsert_session(
                rid,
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
        .insert_member_group(&MemberGroup {
            id: "g_c2".into(),
            room_id: r1.clone(),
            channel_id: c2.clone(),
            name: "Team".into(),
            parent_group_id: None,
            deleted_at: None,
        })
        .await
        .unwrap();

    let mk = |id: &str, name: &str, sid: &str, gid: Option<&str>, mode: HostingMode| Member {
        id: id.into(),
        kind: MemberKind::Agent,
        session_id: Some(sid.into()),
        group_id: gid.map(str::to_string),
        name: name.into(),
        initials: "A".into(),
        presence: Presence::Available,
        activity: "idle".into(),
        activity_source: "codex".into(),
        observed_at: Some(now),
        deleted_at: None,
        hosting_mode: mode,
        last_external_seen_at: None,
    };

    storage
        .insert_member(
            &r1,
            &c1,
            &mk("m_c1", "产品", s_single, None, HostingMode::External),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &r1,
            &c1,
            &mk("m_multi_c1", "Multi1", s_multi, None, HostingMode::Managed),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &r1,
            &c2,
            &mk(
                "m_multi_c2",
                "Multi2",
                s_multi,
                Some("g_c2"),
                HostingMode::Managed,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &r1,
            &c3,
            &mk("m_multi_c3", "Multi3", s_multi, None, HostingMode::Managed),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &r1,
            &c2,
            &mk(
                "m_t2",
                "Worker2",
                s_target,
                Some("g_c2"),
                HostingMode::Managed,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &r1,
            &c5,
            &mk("m_t5", "Worker5", s_target, None, HostingMode::Managed),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &r1,
            &c4,
            &mk("m_arch", "Archived", s_arch, None, HostingMode::Managed),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &r2,
            &r2c1,
            &mk("m_other", "Other", s_other, None, HostingMode::Managed),
        )
        .await
        .unwrap();

    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();
    let app = build_app(state.clone());

    let send = |method: &str, uri: &str, body: Option<Value>, hdrs: &[(&str, &str)]| {
        let app = app.clone();
        let method = method.to_string();
        let uri = uri.to_string();
        let hdrs: Vec<(String, String)> = hdrs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        async move {
            let mut b = Request::builder().method(method.as_str()).uri(uri.as_str());
            if body.is_some() {
                b = b.header(header::CONTENT_TYPE, "application/json");
            }
            for (k, v) in hdrs {
                b = b.header(k, v);
            }
            let resp = app
                .oneshot(
                    b.body(match body {
                        Some(v) => Body::from(v.to_string()),
                        None => Body::empty(),
                    })
                    .unwrap(),
                )
                .await
                .unwrap();
            let status = resp.status();
            let raw = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
            let val: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
            (status, val)
        }
    };

    // 1. Single-channel session s_single publishes cross-channel c1 -> c2 (auto-resolved).
    let (st, created) = send(
        "POST",
        &format!("/api/channel/{c2}/message"),
        Some(json!({
            "publicationId": "pub-x-1",
            "content": "启动任务",
            "mentionedMemberIds": ["m_t2"],
        })),
        &[("X-Conflua-Session-Id", s_single)],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(created["senderId"], "m_c1");
    assert_eq!(created["senderName"], "产品");
    assert_eq!(created["senderChannelId"], c1);
    assert_eq!(created["senderChannelName"], "main");
    assert!(state.external_sessions.is_recently_active(s_single));
    let m_c1_after = storage
        .find_member(&r1, &c1, "m_c1")
        .await
        .unwrap()
        .unwrap();
    assert!(m_c1_after.last_external_seen_at.is_some());

    // Idempotent replay + publication lookup.
    let (st, replay) = send(
        "POST",
        &format!("/api/channel/{c2}/message"),
        Some(json!({
            "publicationId": "pub-x-1",
            "content": "启动任务",
            "mentionedMemberIds": ["m_t2"],
        })),
        &[("X-Conflua-Session-Id", s_single)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(replay["senderChannelId"], c1);
    assert_eq!(replay["senderChannelName"], "main");

    let (st, got_pub) = send(
        "GET",
        &format!("/api/channel/{c2}/publication/pub-x-1"),
        None,
        &[("X-Conflua-Session-Id", s_single)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(got_pub["id"], created["id"]);
    assert_eq!(got_pub["senderChannelId"], c1);

    // Existing single-channel endpoint must still reject unjoined session with 404.
    let (st, single_err) = send(
        "GET",
        &format!("/api/channel/{c2}/session/{s_single}/member"),
        None,
        &[("X-Conflua-Session-Id", s_single)],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(single_err["code"], "session_not_joined");

    // 2. Cross-room rejection & archived target/source checks.
    let (st, cross_err) = send(
        "POST",
        &format!("/api/channel/{c2}/message"),
        Some(json!({
            "publicationId": "pub-cross-room",
            "content": "forbidden",
            "mentionedMemberIds": ["m_t2"],
        })),
        &[("X-Conflua-Session-Id", s_other)],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(cross_err["code"], "session_not_joined");

    let (st, cross_pub_err) = send(
        "GET",
        &format!("/api/channel/{c2}/publication/pub-x-1"),
        None,
        &[("X-Conflua-Session-Id", s_other)],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(cross_pub_err["code"], "session_not_joined");

    let (st, arch_target_err) = send(
        "POST",
        &format!("/api/channel/{c4}/message"),
        Some(json!({
            "publicationId": "pub-arch-target",
            "content": "nope",
            "mentionedMemberIds": ["m_arch"],
        })),
        &[("X-Conflua-Session-Id", s_single)],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(arch_target_err["code"], "channel_archived");

    let (st, arch_src_err) = send(
        "POST",
        &format!("/api/channel/{c2}/message"),
        Some(json!({
            "publicationId": "pub-arch-src",
            "content": "nope",
            "mentionedMemberIds": ["m_t2"],
            "sourceChannelId": c4,
        })),
        &[("X-Conflua-Session-Id", s_single)],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(arch_src_err["code"], "channel_archived");

    // 3. Multi-channel disambiguation & same-channel preference.
    let (st, local_pref) = send(
        "POST",
        &format!("/api/channel/{c2}/message"),
        Some(json!({
            "publicationId": "pub-local-pref",
            "content": "same channel preferred",
            "mentionedMemberIds": ["m_t2"],
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(local_pref["senderId"], "m_multi_c2");
    assert!(local_pref.get("senderChannelId").is_none());
    assert!(local_pref.get("senderChannelName").is_none());

    let (st, amb_err) = send(
        "POST",
        &format!("/api/channel/{c5}/message"),
        Some(json!({
            "publicationId": "pub-amb",
            "content": "ambiguous",
            "mentionedMemberIds": ["m_t5"],
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(amb_err["code"], "ambiguous_source_channel");
    assert_eq!(
        amb_err["details"]["candidates"].as_array().unwrap().len(),
        3
    );

    let (st, blank_src_err) = send(
        "POST",
        &format!("/api/channel/{c5}/message"),
        Some(json!({
            "publicationId": "pub-blank-src",
            "content": "bad src",
            "mentionedMemberIds": ["m_t5"],
            "sourceChannelId": "   ",
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(blank_src_err["code"], "validation_error");

    // Explicit snake_case source_channel_id succeeds.
    let (st, disambig) = send(
        "POST",
        &format!("/api/channel/{c5}/message"),
        Some(json!({
            "publicationId": "pub-disambig",
            "content": "from c1",
            "mentionedMemberIds": ["m_t5"],
            "source_channel_id": c1,
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(disambig["senderId"], "m_multi_c1");
    assert_eq!(disambig["senderChannelId"], c1);
    assert_eq!(disambig["senderChannelName"], "main");

    let (st, amb_pub_err) = send(
        "GET",
        &format!("/api/channel/{c5}/publication/pub-disambig"),
        None,
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(amb_pub_err["code"], "ambiguous_source_channel");

    let (st, pub_snake) = send(
        "GET",
        &format!("/api/channel/{c5}/publication/pub-disambig?source_channel_id={c1}"),
        None,
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pub_snake["id"], disambig["id"]);

    let (st, pub_camel) = send(
        "GET",
        &format!("/api/channel/{c5}/publication/pub-disambig?sourceChannelId={c1}"),
        None,
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pub_camel["id"], disambig["id"]);

    // /member/{member_id}/... uniquely disambiguates without sourceChannelId.
    let (st, by_member) = send(
        "POST",
        &format!("/api/channel/{c5}/member/m_multi_c1/message"),
        Some(json!({
            "publicationId": "pub-by-member",
            "content": "via member path",
            "mentionedMemberIds": ["m_t5"],
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(by_member["senderId"], "m_multi_c1");
    assert_eq!(by_member["senderChannelId"], c1);

    let (st, got_by_member) = send(
        "GET",
        &format!("/api/channel/{c5}/member/m_multi_c1/publication/pub-by-member"),
        None,
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(got_by_member["id"], by_member["id"]);

    let (st, mismatch_err) = send(
        "POST",
        &format!("/api/channel/{c5}/member/m_t5/message"),
        Some(json!({
            "publicationId": "pub-mismatch",
            "content": "impersonate",
            "mentionedMemberIds": ["m_t5"],
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(mismatch_err["code"], "member_session_mismatch");

    let (st, missing_member_err) = send(
        "POST",
        &format!("/api/channel/{c5}/member/m_does_not_exist/message"),
        Some(json!({
            "publicationId": "pub-missing",
            "content": "missing",
            "mentionedMemberIds": ["m_t5"],
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(missing_member_err["code"], "member_not_found");

    // Explicit sourceChannelId where caller IS joined: distinguish mismatch (403) & missing (404)
    // instead of reporting session_not_joined, while archived source still yields 409.
    let (st, mismatch_with_src) = send(
        "POST",
        &format!("/api/channel/{c5}/member/m_c1/message"),
        Some(json!({
            "publicationId": "pub-mismatch-src",
            "content": "impersonate with explicit source",
            "mentionedMemberIds": ["m_t5"],
            "sourceChannelId": c1,
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(mismatch_with_src["code"], "member_session_mismatch");

    let (st, missing_with_src) = send(
        "POST",
        &format!("/api/channel/{c5}/member/m_does_not_exist/message"),
        Some(json!({
            "publicationId": "pub-missing-src",
            "content": "missing with explicit source",
            "mentionedMemberIds": ["m_t5"],
            "sourceChannelId": c1,
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(missing_with_src["code"], "member_not_found");

    let (st, arch_member_src) = send(
        "POST",
        &format!("/api/channel/{c5}/member/m_arch/message"),
        Some(json!({
            "publicationId": "pub-arch-member-src",
            "content": "archived source via member path",
            "mentionedMemberIds": ["m_t5"],
            "sourceChannelId": c4,
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(arch_member_src["code"], "channel_archived");

    // 4. Same-session self-delivery loop guard.
    let (st, self_loop_err) = send(
        "POST",
        &format!("/api/channel/{c2}/message"),
        Some(json!({
            "publicationId": "pub-loop-only",
            "content": "ping myself",
            "mentionedMemberIds": ["m_multi_c2"],
            "sourceChannelId": c1,
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(self_loop_err["code"], "no_other_recipients");

    let (st, group_filtered) = send(
        "POST",
        &format!("/api/channel/{c2}/message"),
        Some(json!({
            "publicationId": "pub-loop-group",
            "content": "ping team",
            "mentionedGroupIds": ["g_c2"],
            "sourceChannelId": c1,
        })),
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(group_filtered["recipientIds"], json!(["m_t2"]));

    // 5. Read-only GET publication remains allowed after target channel is archived.
    let mut c5_ch = storage.find_channel(&c5).await.unwrap().unwrap();
    c5_ch.status = ChannelStatus::Archived;
    c5_ch.archived_at = Some(Utc::now());
    storage.update_channel(&c5_ch).await.unwrap();
    let (st, ro_pub) = send(
        "GET",
        &format!("/api/channel/{c5}/publication/pub-disambig?sourceChannelId={c1}"),
        None,
        &[("X-Conflua-Session-Id", s_multi)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ro_pub["id"], disambig["id"]);

    // 6. Cross-channel image upload (single & multi-channel succeed, cross-room 404, archived 409).
    let make_chunk = |chunk_type: &[u8; 4], payload: &[u8]| -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + payload.len());
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(chunk_type);
        out.extend_from_slice(payload);
        let mut crc: u32 = 0xFFFF_FFFF;
        for &byte in chunk_type.iter().chain(payload.iter()) {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        out.extend_from_slice(&(!crc).to_be_bytes());
        out
    };
    let mut png_1x1 = Vec::new();
    png_1x1.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    png_1x1.extend_from_slice(&make_chunk(
        b"IHDR",
        &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0],
    ));
    // zlib stored block for 4 zero bytes (filter=0, R=0, G=0, B=0) + Adler-32 (s1=1, s2=4).
    png_1x1.extend_from_slice(&make_chunk(
        b"IDAT",
        &[
            0x78, 0x01, 0x01, 0x04, 0x00, 0xFB, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00,
            0x01,
        ],
    ));
    png_1x1.extend_from_slice(&make_chunk(b"IEND", &[]));
    let upload_png = |ch_id: &str, sid: &str| {
        let app = app.clone();
        let ch_id = ch_id.to_string();
        let sid = sid.to_string();
        let png_1x1 = png_1x1.clone();
        async move {
            let boundary = "conflua-x-boundary";
            let mut body = Vec::new();
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dot.png\"\r\nContent-Type: image/png\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(&png_1x1);
            body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
            let resp = app
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/channel/{ch_id}/image"))
                        .header(
                            header::CONTENT_TYPE,
                            format!("multipart/form-data; boundary={boundary}"),
                        )
                        .header("X-Conflua-Session-Id", sid)
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            let st = resp.status();
            let raw = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
            let val: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
            (st, val)
        }
    };

    let (st, img_single) = upload_png(&c2, s_single).await;
    assert_eq!(st, StatusCode::CREATED);
    assert!(img_single["url"]
        .as_str()
        .unwrap()
        .starts_with(&format!("/api/channel/{c2}/image/")));

    // Uploaded cross-channel image can be published in a cross-channel message to c2.
    let img_md = img_single["markdown"].as_str().unwrap();
    let (st, msg_with_img) = send(
        "POST",
        &format!("/api/channel/{c2}/message"),
        Some(json!({
            "publicationId": "pub-x-img",
            "content": format!("附截图 {img_md}"),
            "mentionedMemberIds": ["m_t2"],
        })),
        &[("X-Conflua-Session-Id", s_single)],
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(msg_with_img["senderChannelId"], c1);
    assert!(msg_with_img["content"].as_str().unwrap().contains(img_md));

    // Multi-channel session uploading to unjoined active c6 does not trigger ambiguous_source_channel.
    let (st, img_multi) = upload_png(&c6, s_multi).await;
    assert_eq!(st, StatusCode::CREATED);
    assert!(img_multi["url"]
        .as_str()
        .unwrap()
        .starts_with(&format!("/api/channel/{c6}/image/")));

    let (st, img_arch) = upload_png(&c4, s_single).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(img_arch["code"], "channel_archived");

    let (st, img_cross) = upload_png(&c2, s_other).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(img_cross["code"], "session_not_joined");
}
