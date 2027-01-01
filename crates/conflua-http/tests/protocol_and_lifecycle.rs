use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use chrono::Utc;
use conflua_domain::models::{
    Channel, ChannelStatus, Delivery, DeliveryMode, DeliveryStatus, HostingMode, Member,
    MemberKind, Message, Presence, Room, Session, WorkspaceKind,
};
use conflua_domain::preferences::StoredPreferences;
use conflua_http::runtime_adapter::StorageDeliveryCoordinator;
use conflua_http::{build_app, prepare_remote_access, AppConfig, AppState};
use conflua_remote::{AccessMode, CreatePeerRequest, RemoteAccessManager};
use conflua_runtimes::dispatch::DeliveryCoordinator;
use conflua_runtimes::manager::{RuntimeManager, RuntimeManagerConfig};
use conflua_storage::files::preferences::PreferencesStore;
use conflua_storage::repo::messages::INTERRUPTED_SUBMISSION_ERROR;
use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
use serde_json::{json, Value};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("invalid JSON ({e}): {}", String::from_utf8_lossy(&bytes)))
}

async fn send_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let builder = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(payload) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&payload).unwrap()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let data = read_json(resp).await;
    (status, data)
}

fn build_png_multipart(boundary: &str, filename: &str) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(TINY_PNG);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

async fn seed_bound_agent(
    storage: &Storage,
    room_id: &str,
    ch_id: &str,
    member_id: &str,
    session_id: &str,
    name: &str,
) {
    let now = Utc::now();
    storage
        .upsert_session(
            room_id,
            &Session {
                id: session_id.into(),
                name: name.into(),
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
                id: member_id.into(),
                kind: MemberKind::Agent,
                session_id: Some(session_id.into()),
                group_id: None,
                name: name.into(),
                initials: "B".into(),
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
}

#[tokio::test]
async fn core_crud_dag_cycle_snapshot_around_seq_and_archived_image_upload_guard() {
    let dir = tempdir().unwrap();
    let ws = dir.path().join("project");
    std::fs::create_dir_all(&ws).unwrap();
    let db = dir.path().join("core-crud.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();
    let app = build_app(state);

    // 1. Create room -> create feature channel -> seed bound agent.
    let (st, room) = send_json(
        &app,
        Method::POST,
        "/api/room",
        Some(json!({"name": "Alpha", "workspacePath": ws.to_string_lossy()})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let room_id = room["id"].as_str().unwrap().to_string();

    let (st, ch_created) = send_json(
        &app,
        Method::POST,
        &format!("/api/room/{room_id}/channel"),
        Some(json!({"name": "Feature", "description": "", "useWorktree": false})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ch_id = ch_created["id"].as_str().unwrap().to_string();

    let bot_id = "m_core_bot".to_string();
    seed_bound_agent(&storage, &room_id, &ch_id, &bot_id, "sess-core-bot", "Bot").await;

    // 2. Publish 10 messages and verify GET /snapshot?around_seq=... windows + mutual exclusion 422.
    for idx in 1..=10 {
        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({
                "content": format!("message #{idx}"),
                "publicationId": format!("pub-snap-{idx}"),
                "mentionedMemberIds": [bot_id],
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    let (st, snap_mid) = send_json(
        &app,
        Method::GET,
        &format!("/api/channel/{ch_id}/snapshot?around_seq=5&limit=5"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let seqs: Vec<i64> = snap_mid["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["seq"].as_i64().unwrap())
        .collect();
    assert!(
        seqs.contains(&5),
        "around_seq=5 window must include seq 5: {seqs:?}"
    );
    assert_eq!(snap_mid["hasMore"], true);
    assert_eq!(snap_mid["hasNewer"], true);

    // Mutually exclusive cursors -> 422 validation_error.
    let (st, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/channel/{ch_id}/snapshot?around_seq=5&before_seq=8"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    // 3. Task DAG cycle rejection (T1 -> T2 -> T1 -> 409).
    let (st, t1) = send_json(
        &app,
        Method::POST,
        &format!("/api/channel/{ch_id}/task"),
        Some(json!({"title": "Task 1"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let t1_id = t1["id"].as_str().unwrap().to_string();

    let (st, t2) = send_json(
        &app,
        Method::POST,
        &format!("/api/channel/{ch_id}/task"),
        Some(json!({"title": "Task 2", "dependsOnTaskIds": [t1_id]})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let t2_id = t2["id"].as_str().unwrap().to_string();

    let (st, cycle_err) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/channel/{ch_id}/task/{t1_id}"),
        Some(json!({"dependsOnTaskIds": [t2_id]})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert!(cycle_err["code"].is_string());

    // 4. Archive channel -> multipart image upload returns 409 channel_archived.
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/channel/{ch_id}/archive"),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let boundary = "confluaTestBoundary";
    let upload_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/channel/{ch_id}/image"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(build_png_multipart(boundary, "shot.png")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(upload_resp.status(), StatusCode::CONFLICT);
    let upload_err = read_json(upload_resp).await;
    assert_eq!(upload_err["code"], "channel_archived");
}

#[tokio::test]
async fn startup_submitting_delivery_recovery_is_visible_via_http_and_events() {
    let dir = tempdir().unwrap();
    let ws = dir.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let ws_str = ws.to_string_lossy().to_string();

    let db = dir.path().join("recovery.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r_rec".into(),
            name: "Rec".into(),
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
            id: "ch_rec".into(),
            room_id: "r_rec".into(),
            name: "Main".into(),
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
    storage
        .insert_member(
            "r_rec",
            "ch_rec",
            &Member {
                id: "m_rec_h".into(),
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
            "r_rec",
            &Session {
                id: "sess-rec-1".into(),
                name: "RecWorker".into(),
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
            "r_rec",
            "ch_rec",
            &Member {
                id: "m_rec_a".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-rec-1".into()),
                group_id: None,
                name: "Worker".into(),
                initials: "W".into(),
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
        .insert_message(
            "r_rec",
            "ch_rec",
            &Message {
                id: "msg_rec_1".into(),
                publication_id: Some("pub_rec_1".into()),
                seq: 1,
                sender_id: "m_rec_h".into(),
                sender_name: "用户".into(),
                sender_channel_id: None,
                sender_channel_name: None,
                content: "in-flight before restart".into(),
                capabilities: vec![],
                mentioned_member_ids: vec!["m_rec_a".into()],
                mentioned_group_ids: vec![],
                group_mentions: vec![],
                recipient_ids: vec!["m_rec_a".into()],
                reply_to_message_id: None,
                created_at: now,
                deliveries: vec![Delivery {
                    id: "del_rec_1".into(),
                    target_member_id: "m_rec_a".into(),
                    target_session_id: "sess-rec-1".into(),
                    client_message_id: "cm_rec_1".into(),
                    status: DeliveryStatus::Submitting,
                    updated_at: now,
                    deleted_at: None,
                    queued_at: None,
                    received_at: None,
                    received_item_id: None,
                    received_turn_id: None,
                    activation_attempted_at: None,
                    note: None,
                    queued_submission_id: None,
                    receipt: None,
                    error: None,
                    submission_method: None,
                    steered_turn_id: None,
                    delivery_mode: DeliveryMode::Push,
                }],
                message_kind: conflua_domain::models::MessageKind::Chat,
                direct_meta: None,
            },
        )
        .await
        .unwrap();

    // Run startup recovery through StorageDeliveryCoordinator.
    let manager = Arc::new(RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
        Arc::new(StoredPreferences::default),
    ));
    let coordinator = StorageDeliveryCoordinator::new(storage.clone(), manager);
    coordinator.recover().await.unwrap();

    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage,
    )
    .unwrap();
    let app = build_app(state);

    let (st, msg) = send_json(
        &app,
        Method::GET,
        "/api/channel/ch_rec/message/msg_rec_1",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let deliveries = msg["deliveries"].as_array().unwrap();
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0]["status"], "unknown");
    assert_eq!(deliveries[0]["error"], INTERRUPTED_SUBMISSION_ERROR);

    let (st, events) = send_json(
        &app,
        Method::GET,
        "/api/channel/ch_rec/event?after_event_id=0",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(events["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|ev| ev["kind"] == "delivery"));
}

#[tokio::test]
async fn multimodal_image_upload_and_multi_agent_delivery_projection() {
    let dir = tempdir().unwrap();
    let ws = dir.path().join("ws");
    std::fs::create_dir_all(ws.join("docs")).unwrap();
    std::fs::write(ws.join("docs/diagram.png"), TINY_PNG).unwrap();
    let ws_str = ws.to_string_lossy().to_string();

    let db = dir.path().join("multimodal.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let images_root = cfg.effective_images_root();
    let state = AppState::new(cfg, storage.clone()).unwrap();
    let app = build_app(state);

    // Create room + default channel, then seed two managed agent members.
    let (st, room) = send_json(
        &app,
        Method::POST,
        "/api/room",
        Some(json!({"name": "MM", "workspacePath": ws_str})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let room_id = room["id"].as_str().unwrap().to_string();
    let (_, channels) = send_json(
        &app,
        Method::GET,
        &format!("/api/room/{room_id}/channel"),
        None,
    )
    .await;
    let ch_id = channels["channels"][0]["id"].as_str().unwrap().to_string();

    let now = Utc::now();
    for (mid, sid, name) in [
        ("m_mm_1", "sess-mm-1", "AgentOne"),
        ("m_mm_2", "sess-mm-2", "AgentTwo"),
    ] {
        storage
            .upsert_session(
                &room_id,
                &Session {
                    id: sid.into(),
                    name: name.into(),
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
                &room_id,
                &ch_id,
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
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    // Upload a PNG via HTTP multipart.
    let boundary = "confluaMMBoundary";
    let up_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/channel/{ch_id}/image"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(build_png_multipart(boundary, "ui.png")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_resp.status(), StatusCode::CREATED);
    let uploaded = read_json(up_resp).await;
    let uploaded_url = uploaded["url"].as_str().unwrap().to_string();

    // Publish one message referencing both the uploaded image and a workspace image to 2 agents.
    let content =
        format!("Check uploaded ![ui]({uploaded_url}) and workspace ![diag](docs/diagram.png)");
    let (st, pub_msg) = send_json(
        &app,
        Method::POST,
        &format!("/api/channel/{ch_id}/message"),
        Some(json!({
            "content": content,
            "publicationId": "pub-mm-1",
            "mentionedMemberIds": ["m_mm_1", "m_mm_2"],
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(pub_msg["deliveries"].as_array().unwrap().len(), 2);

    // Claim both deliveries via StorageDeliveryCoordinator and verify clean local POSIX paths.
    let manager = Arc::new(RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
        Arc::new(StoredPreferences::default),
    ));
    let coordinator =
        StorageDeliveryCoordinator::new(storage.clone(), manager).with_images_root(images_root);

    let mut claimed_sessions = HashSet::new();
    let empty_excluded = HashSet::new();
    for _ in 0..2 {
        let claimed = coordinator
            .claim_delivery(&empty_excluded)
            .await
            .unwrap()
            .expect("expected pending multimodal delivery");
        claimed_sessions.insert(claimed.request.target_session_id.clone());
        assert!(
            !claimed.request.content.contains("/api/channel/"),
            "delivery content should rewrite managed image URL to local path: {}",
            claimed.request.content
        );
        assert!(
            !claimed.request.content.contains(r"\\?\"),
            "delivery content must never contain Windows verbatim prefix"
        );
        assert_eq!(
            claimed.request.images.len(),
            2,
            "expected both uploaded and workspace images attached"
        );
        for img in &claimed.request.images {
            assert!(
                !img.path.contains(r"\\?\") && !img.path.contains('\\'),
                "image path must be clean POSIX path, got {}",
                img.path
            );
            assert!(std::path::Path::new(&img.path).is_file());
        }
    }
    assert_eq!(claimed_sessions.len(), 2);
}

#[tokio::test]
async fn remote_access_etag_config_gateways_origin_guard_and_peer_pairing_polling() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("remote-http.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
    let prefs = Arc::new(PreferencesStore::new(dir.path().join("preferences.json")));
    let remote_handle = prepare_remote_access(dir.path(), prefs, false)
        .await
        .unwrap();
    let manager = remote_handle.manager().clone();

    let state = AppState::new(cfg, storage)
        .unwrap()
        .with_remote_access(remote_handle.port())
        .with_remote_manager(manager.clone());
    let app = build_app(state);

    // 1. GET /local/remote-access/state returns ETag and supports If-None-Match -> 304.
    let resp1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/local/remote-access/state")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);
    let etag = resp1
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    let resp304 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/local/remote-access/state")
                .header(header::IF_NONE_MATCH, &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp304.status(), StatusCode::NOT_MODIFIED);

    // 2. PUT /local/remote-access/config persists device.json & remote_access.db.
    let (st, saved) = send_json(
        &app,
        Method::PUT,
        "/local/remote-access/config",
        Some(json!({
            "gateUrl": "https://gate.example.com",
            "deviceSecret": "sec_test_1234567890",
            "enabled": false,
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(saved["config"]["gateUrl"], "https://gate.example.com");
    assert!(dir.path().join("device.json").is_file());
    assert!(dir.path().join("remote_access.db").is_file());

    // 3. Gateways CRUD lifecycle: add (enabled) -> delete enabled rejected (409) -> disable clears gateUrl -> delete succeeds.
    let (st, after_add) = send_json(
        &app,
        Method::POST,
        "/local/remote-access/gateways",
        Some(json!({
            "label": "Secondary",
            "url": "https://gate2.example.com",
            "activate": true,
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let gateways = after_add["gateways"].as_array().unwrap();
    let enabled_gw = gateways
        .iter()
        .find(|g| g["enabled"] == true)
        .expect("expected an enabled gateway");
    let enabled_id = enabled_gw["id"].as_str().unwrap().to_string();

    let (st, del_active_err) = send_json(
        &app,
        Method::DELETE,
        &format!("/local/remote-access/gateways/{enabled_id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert!(del_active_err["code"].is_string());

    for gw in gateways {
        let gid = gw["id"].as_str().unwrap();
        let (st, _) = send_json(
            &app,
            Method::PATCH,
            &format!("/local/remote-access/gateways/{gid}"),
            Some(json!({"enabled": false})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
    }
    let (st, final_state) = send_json(&app, Method::GET, "/local/remote-access/state", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(final_state["config"]["gateUrl"], "");

    // Disabled gateway can now be deleted cleanly.
    let (st, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/local/remote-access/gateways/{enabled_id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Cross-origin POST /local/remote-access/enabled -> 403.
    let cross_origin = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/local/remote-access/enabled")
                .header(header::ORIGIN, "https://evil.example.com")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"enabled":false}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

    // Missing pairing/grant -> 404.
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/local/remote-access/pairings/nonexistent/approve",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 4. Remote peer pairing status polling endpoint (create -> pending -> approved, unknown -> 410).
    let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = mock_listener.local_addr().unwrap();
    let mock_status_state = Arc::new(std::sync::Mutex::new("pending".to_string()));
    let expires_at = (Utc::now() + chrono::Duration::minutes(5)).to_rfc3339();
    let exp_post = expires_at.clone();
    let exp_get = expires_at;
    let status_bg = Arc::clone(&mock_status_state);
    let mock_router = axum::Router::new()
        .route(
            "/lan/pairing",
            axum::routing::post(move || {
                let exp = exp_post.clone();
                async move {
                    (
                        StatusCode::OK,
                        axum::Json(json!({
                            "requestId": "req_live_1",
                            "status": "pending",
                            "confirmCode": "123456",
                            "serverDeviceId": "srv-peer-1",
                            "expiresAt": exp,
                        })),
                    )
                }
            }),
        )
        .route(
            "/lan/pairing/{request_id}",
            axum::routing::get(
                move |axum::extract::Path(req_id): axum::extract::Path<String>| {
                    let cur = status_bg.lock().unwrap().clone();
                    let exp = exp_get.clone();
                    async move {
                        (
                            StatusCode::OK,
                            axum::Json(json!({
                                "requestId": req_id,
                                "status": cur,
                                "confirmCode": "123456",
                                "serverDeviceId": "srv-peer-1",
                                "expiresAt": exp,
                            })),
                        )
                    }
                },
            ),
        );
    let mock_srv = tokio::spawn(async move {
        axum::serve(mock_listener, mock_router).await.unwrap();
    });

    let target = manager
        .store()
        .upsert_peer(
            &CreatePeerRequest::new(
                AccessMode::Lan,
                &format!("http://{mock_addr}"),
                "",
                "PeerBox",
            )
            .unwrap(),
            "srv-peer-1",
            None,
        )
        .await
        .unwrap();

    // Initiate pairing first so the local peer client tracks the session ticket.
    let (st, created_ticket) = send_json(
        &app,
        Method::POST,
        &format!("/local/remote-peers/{}/pairing", target.target_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(created_ticket["requestId"], "req_live_1");

    let (st, pending_json) = send_json(
        &app,
        Method::GET,
        &format!(
            "/local/remote-peers/{}/pairing/req_live_1",
            target.target_id
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pending_json["status"], "pending");

    *mock_status_state.lock().unwrap() = "approved".to_string();
    let (st, approved_json) = send_json(
        &app,
        Method::GET,
        &format!(
            "/local/remote-peers/{}/pairing/req_live_1",
            target.target_id
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(approved_json["status"], "approved");

    let (st, _) = send_json(
        &app,
        Method::GET,
        &format!(
            "/local/remote-peers/{}/pairing/req_unknown",
            target.target_id
        ),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::GONE);

    mock_srv.abort();
}

#[tokio::test]
async fn events_pagination_over_200_and_ws_resync_contract() {
    let dir = tempdir().unwrap();
    let ws = dir.path().join("ws-ev");
    std::fs::create_dir_all(&ws).unwrap();
    let db = dir.path().join("events-resync.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let state = AppState::new(
        AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage.clone(),
    )
    .unwrap();
    let app = build_app(state);

    let (_, room) = send_json(
        &app,
        Method::POST,
        "/api/room",
        Some(json!({"name": "EvRoom", "workspacePath": ws.to_string_lossy()})),
    )
    .await;
    let room_id = room["id"].as_str().unwrap().to_string();
    let (_, channels) = send_json(
        &app,
        Method::GET,
        &format!("/api/room/{room_id}/channel"),
        None,
    )
    .await;
    let ch_id = channels["channels"][0]["id"].as_str().unwrap().to_string();

    let bot_id = "m_ev_bot".to_string();
    seed_bound_agent(&storage, &room_id, &ch_id, &bot_id, "sess-ev-bot", "EvBot").await;

    // Create 205 message events so pagination spans >200 limit.
    for i in 1..=205 {
        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({
                "content": format!("ev {i}"),
                "publicationId": format!("pub-ev-{i}"),
                "mentionedMemberIds": [bot_id],
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
    }

    let mut cursor = 0i64;
    let mut total_events = 0usize;
    let mut pages = 0usize;
    loop {
        let (st, page) = send_json(
            &app,
            Method::GET,
            &format!("/api/channel/{ch_id}/event?after_event_id={cursor}&limit=200"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let batch = page["events"].as_array().unwrap();
        total_events += batch.len();
        pages += 1;
        let next_id = page["nextEventId"].as_i64().unwrap();
        assert!(next_id >= cursor);
        cursor = next_id;
        if page["hasMore"] == false {
            break;
        }
        assert_eq!(batch.len(), 200);
        assert!(pages < 10, "unexpected infinite pagination loop");
    }
    assert!(pages >= 2, "expected multiple pages for >200 events");
    assert!(total_events >= 205);

    // Clear the channel so any cursor predating the clear event receives resyncRequired=true and clean close 1000.
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/channel/{ch_id}/clear"),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_app = app.clone();
    let srv = tokio::spawn(async move {
        axum::serve(listener, srv_app).await.unwrap();
    });

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "GET /api/channel/{ch_id}/event/stream?after_event_id=1 HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut b).await.unwrap();
        head.push(b[0]);
    }
    assert!(String::from_utf8_lossy(&head).starts_with("HTTP/1.1 101"));

    // Read text frame with resyncRequired=true followed by Close(1000).
    let (saw_resync, close_code) = tokio::time::timeout(Duration::from_secs(3), async {
        let mut saw_resync = false;
        loop {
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
            if opcode == 1 {
                let frame: Value = serde_json::from_slice(&payload).unwrap();
                if frame["resyncRequired"] == true {
                    saw_resync = true;
                }
            } else if opcode == 8 {
                assert!(
                    payload.len() >= 2,
                    "close frame must include 2-byte status code"
                );
                return (saw_resync, u16::from_be_bytes([payload[0], payload[1]]));
            }
        }
    })
    .await
    .expect("timed out waiting for WS resync frame and close");
    assert!(saw_resync, "expected WS frame with resyncRequired=true");
    assert_eq!(close_code, 1000);

    srv.abort();
}

#[tokio::test]
async fn lossless_restart_preserves_db_preferences_and_remote_identity() {
    let user_root = tempdir().unwrap();
    let ws = user_root.path().join("workspace");
    std::fs::create_dir_all(&ws).unwrap();
    let db_path = user_root.path().join("conflua.db");

    // Boot 1: write room, message, task, preferences, and remote device identity.
    let (room_id, ch_id, server_device_id) = {
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let prefs = Arc::new(PreferencesStore::new(
            user_root.path().join("preferences.json"),
        ));
        let remote = RemoteAccessManager::open(user_root.path(), Some(prefs), 60.0)
            .await
            .unwrap();
        let device_id = remote.get_config().server_device_id.clone();

        let state = AppState::new(
            AppConfig::new(
                user_root.path().to_path_buf(),
                user_root.path().join("static"),
            ),
            storage.clone(),
        )
        .unwrap()
        .with_remote_manager(remote);
        let app = build_app(state);

        let (st, room) = send_json(
            &app,
            Method::POST,
            "/api/room",
            Some(json!({"name": "PersistentRoom", "workspacePath": ws.to_string_lossy()})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let room_id = room["id"].as_str().unwrap().to_string();
        let (_, chs) = send_json(
            &app,
            Method::GET,
            &format!("/api/room/{room_id}/channel"),
            None,
        )
        .await;
        let ch_id = chs["channels"][0]["id"].as_str().unwrap().to_string();

        let bot_id = "m_restart_bot".to_string();
        seed_bound_agent(
            &storage,
            &room_id,
            &ch_id,
            &bot_id,
            "sess-restart-bot",
            "RestartBot",
        )
        .await;

        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({
                "content": "survives restart",
                "publicationId": "pub-restart-1",
                "mentionedMemberIds": [bot_id],
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);

        let (st, _) = send_json(
            &app,
            Method::POST,
            &format!("/api/channel/{ch_id}/task"),
            Some(json!({"title": "Persistent Task"})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);

        let (st, _) = send_json(
            &app,
            Method::PATCH,
            "/api/preferences",
            Some(json!({"language": "en"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        storage.pool().close().await;
        (room_id, ch_id, device_id)
    };

    // Boot 2: reopen the exact same user_root and confirm zero data loss.
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let prefs = Arc::new(PreferencesStore::new(
        user_root.path().join("preferences.json"),
    ));
    let remote = RemoteAccessManager::open(user_root.path(), Some(prefs), 60.0)
        .await
        .unwrap();
    assert_eq!(remote.get_config().server_device_id, server_device_id);

    let state = AppState::new(
        AppConfig::new(
            user_root.path().to_path_buf(),
            user_root.path().join("static"),
        ),
        storage.clone(),
    )
    .unwrap()
    .with_remote_manager(remote);
    let app = build_app(state);

    let (st, rooms) = send_json(&app, Method::GET, "/api/room", None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(rooms.as_array().unwrap().iter().any(|r| r["id"] == room_id));

    let (st, msgs) = send_json(
        &app,
        Method::GET,
        &format!("/api/channel/{ch_id}/message"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(msgs["messages"][0]["content"], "survives restart");

    let (st, tasks) = send_json(
        &app,
        Method::GET,
        &format!("/api/channel/{ch_id}/task"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(tasks["tasks"][0]["title"], "Persistent Task");

    let (st, pref_json) = send_json(&app, Method::GET, "/api/preferences", None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pref_json["language"], "en");

    storage.pool().close().await;
}
