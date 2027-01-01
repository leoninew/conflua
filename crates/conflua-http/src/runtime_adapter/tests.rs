use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use conflua_domain::models::{
    CapabilityReference, Delivery, DeliveryMode, DeliveryStatus, HostingMode, Presence,
    SubmissionMethod,
};
use conflua_runtimes::dispatch::{
    DeliveryCoordinator, DeliveryOutcome, DeliveryOutcomeKind, PresenceRefresher,
};
use conflua_runtimes::manager::{RuntimeManager, RuntimeManagerConfig};
use conflua_storage::files::DEFAULT_MAX_IMAGE_BYTES;
#[cfg(unix)]
use conflua_storage::QUEUED_NOTE;
use conflua_storage::{DbPool, LocalImageStore, PreferencesStore, Storage};
use serde_json::json;
#[cfg(unix)]
use serde_json::Value;

use crate::ports::RuntimeAdapterPort;
use crate::state::ExternalSessionTracker;

use super::delivery_images::project_delivery_content_and_images;
use super::*;
use conflua_domain::models::{
    Channel, ChannelStatus, Member, MemberKind, Message, Room, Session, WorkspaceKind,
};
use conflua_domain::tsid::new_tsid;
use conflua_runtimes::traits::{DeliveryReceipt, SubmissionMethod as RtSubmissionMethod};
use conflua_storage::{migrate_sqlite, open_sqlite_pool, PublishOutcome};
use tempfile::tempdir;

#[tokio::test]
async fn storage_delivery_coordinator_probes_claims_atomically_and_completes_with_event() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("coord.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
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
    storage
        .upsert_session(
            "r1",
            &Session {
                id: "sess-1".into(),
                name: "worker".into(),
                provider: "openai".into(),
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
                activity_source: "ui".into(),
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
                session_id: Some("sess-1".into()),
                group_id: None,
                name: "Bot".into(),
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

    let prefs_path = dir.path().join("prefs.json");
    std::fs::write(
        &prefs_path,
        serde_json::to_string(&json!({
            "agents": {
                "codex": {
                    "path": dir.path().join("missing-codex-bin").to_string_lossy()
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let prefs = Arc::new(PreferencesStore::new(prefs_path));
    let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
    let manager = Arc::new(RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
        prefs_fn,
    ));
    let coord = StorageDeliveryCoordinator::new(storage.clone(), manager);

    // Idle probe returns None without mutating anything.
    assert!(coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .is_none());

    let delivery_id = new_tsid();
    let mut msg = Message {
        id: new_tsid(),
        publication_id: Some("pub-coord-1".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "hello bot".into(),
        capabilities: vec![CapabilityReference::Skill {
            id: "flow".into(),
            name: "Flow".into(),
        }],
        mentioned_member_ids: vec!["a1".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: delivery_id.clone(),
            target_member_id: "a1".into(),
            target_session_id: "sess-1".into(),
            client_message_id: "cm-coord-1".into(),
            status: DeliveryStatus::Pending,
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
            delivery_mode: conflua_domain::models::DeliveryMode::Push,
        }],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    let created = match storage
        .publish_message_atomic("r1", "c1", &mut msg)
        .await
        .unwrap()
    {
        PublishOutcome::Created(m) => m,
        PublishOutcome::Existing(_) => panic!("expected created"),
    };

    // Excluded session skips claim.
    let excl = HashSet::from(["sess-1".to_string()]);
    assert!(coord.claim_delivery(&excl).await.unwrap().is_none());

    // Atomic claim transitions to submitting and populates full request payload.
    let claimed = coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .expect("must claim pending delivery");
    assert_eq!(claimed.request.delivery_id, delivery_id);
    assert_eq!(claimed.request.sender, "用户（u1）");
    assert_eq!(claimed.request.recipient, "Bot（a1）");
    assert_eq!(claimed.request.capabilities.len(), 1);
    assert_eq!(claimed.request.capabilities[0].kind, "skill");
    assert_eq!(claimed.request.sender_channel_id, None);
    assert!(!claimed.request.render_text().contains("senderChannelId:"));
    assert!(claimed.request.steer_if_active);
    // Second claim while submitting returns None.
    assert!(coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .is_none());

    // Simulate crash recovery on a second submitting delivery
    let crash_delivery_id = new_tsid();
    let mut crash_msg = Message {
        id: new_tsid(),
        publication_id: Some("pub-coord-crash".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "interrupted".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: crash_delivery_id.clone(),
            target_member_id: "a1".into(),
            target_session_id: "sess-1".into(),
            client_message_id: "cm-coord-crash".into(),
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
            delivery_mode: conflua_domain::models::DeliveryMode::Push,
        }],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    let crash_created = match storage
        .publish_message_atomic("r1", "c1", &mut crash_msg)
        .await
        .unwrap()
    {
        PublishOutcome::Created(m) => m,
        PublishOutcome::Existing(_) => panic!("expected created"),
    };
    coord.recover().await.expect("recover must succeed");
    let crash_loaded = storage
        .find_message("r1", "c1", &crash_created.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(crash_loaded.deliveries[0].status, DeliveryStatus::Unknown);
    assert_eq!(
        crash_loaded.deliveries[0].error.as_deref(),
        Some(conflua_storage::repo::messages::INTERRUPTED_SUBMISSION_ERROR)
    );

    // Complete updates delivery + appends room_event atomically.
    let before_ev = storage.latest_event_id("r1", "c1").await.unwrap();
    coord
        .complete(DeliveryOutcome {
            delivery_id: delivery_id.clone(),
            target_session_id: "sess-1".into(),
            kind: DeliveryOutcomeKind::Submitted,
            receipt: Some(DeliveryReceipt {
                submission_id: "sub-coord-1".into(),
                method: RtSubmissionMethod::Queue,
                raw: json!({ "ok": true }),
            }),
            error: None,
        })
        .await;

    let loaded = storage
        .find_message("r1", "c1", &created.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded.deliveries[0].status, DeliveryStatus::Queued);
    assert_eq!(
        loaded.deliveries[0].queued_submission_id.as_deref(),
        Some("sub-coord-1")
    );
    assert_eq!(
        loaded.deliveries[0].note.as_deref(),
        Some(ACTIVATION_UNKNOWN_NOTE)
    );
    let events = storage
        .list_room_events_after("r1", "c1", before_ev, 10)
        .await
        .unwrap();
    assert_eq!(events.len(), 2);
    assert!(events
        .iter()
        .all(|ev| ev.kind == "delivery" && ev.entity_id == delivery_id));

    storage.pool().close().await;
}

#[tokio::test]
async fn start_live_runtimes_wires_dispatcher_wake_handle() {
    let dir = tempdir().unwrap();
    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let db_path = data_dir.join("conflua.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));

    let (adapter, handle) = start_live_runtimes_with_schema(
        "http://127.0.0.1:0",
        dir.path().to_path_buf(),
        storage.clone(),
        prefs,
        None,
    );
    assert!(
        adapter.dispatcher_wake.lock().unwrap().is_some(),
        "start_live_runtimes must wire DeliveryRunner::wake_handle() into LiveRuntimeAdapter"
    );
    adapter.wake_dispatcher();
    handle.shutdown().await;
    storage.pool().close().await;
}

#[tokio::test]
async fn delivery_outcome_4_state_classification_and_presence_refresher_work() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("phase5_coord.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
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
            name: "default".into(),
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
                id: "sess-agy".into(),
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
    storage
        .insert_member(
            "r1",
            "c1",
            &Member {
                id: "u1".into(),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "User".into(),
                initials: "U".into(),
                presence: Presence::Available,
                activity: "online".into(),
                activity_source: "ui".into(),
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
                session_id: Some("sess-agy".into()),
                group_id: None,
                name: "AgyBot".into(),
                initials: "AB".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "antigravity".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));
    let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
    let manager = Arc::new(RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
        prefs_fn,
    ));
    let coord = StorageDeliveryCoordinator::new(storage.clone(), Arc::clone(&manager));
    let presence_pings: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let pings_clone = Arc::clone(&presence_pings);
    coord.set_request_presence(Arc::new(move |sid: &str| {
        pings_clone.lock().unwrap().push(sid.to_string());
    }));

    // Verify exponential backoff sequence: 1, 2, 4, 8, 16, 30, 30
    let seq: Vec<i64> = (0..7)
        .map(|_| coord.next_defer_backoff_seconds("d-backoff"))
        .collect();
    assert_eq!(seq, vec![1, 2, 4, 8, 16, 30, 30]);

    let publish_one = |id: &str, pub_id: &str| {
        let storage = storage.clone();
        let id = id.to_string();
        let pub_id = pub_id.to_string();
        async move {
            let mut msg = Message {
                id: format!("m-{id}"),
                publication_id: Some(pub_id),
                seq: 0,
                sender_id: "u1".into(),
                sender_name: "User".into(),
                sender_channel_id: None,
                sender_channel_name: None,
                content: format!("msg {id}"),
                capabilities: vec![],
                mentioned_member_ids: vec!["a1".into()],
                mentioned_group_ids: vec![],
                group_mentions: vec![],
                recipient_ids: vec!["a1".into()],
                reply_to_message_id: None,
                created_at: now,
                deliveries: vec![Delivery {
                    id: id.clone(),
                    target_member_id: "a1".into(),
                    target_session_id: "sess-agy".into(),
                    client_message_id: format!("cm-{id}"),
                    status: DeliveryStatus::Pending,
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
                    delivery_mode: conflua_domain::models::DeliveryMode::Push,
                }],
                message_kind: conflua_domain::models::MessageKind::Chat,
                direct_meta: None,
            };
            storage
                .publish_message_atomic("r1", "c1", &mut msg)
                .await
                .unwrap();
        }
    };

    // 1. Prompt Submitted -> Received + submission_method=Prompt + wakes presence refresh!
    publish_one("d-prompt", "pub-p1").await;
    let c1 = coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(c1.request.delivery_id, "d-prompt");
    coord
        .complete(DeliveryOutcome {
            delivery_id: "d-prompt".into(),
            target_session_id: "sess-agy".into(),
            kind: DeliveryOutcomeKind::Submitted,
            receipt: Some(DeliveryReceipt {
                submission_id: "acp-turn-1".into(),
                method: RtSubmissionMethod::Prompt,
                raw: json!({ "accepted": true }),
            }),
            error: None,
        })
        .await;
    let m_prompt = storage
        .find_message("r1", "c1", "m-d-prompt")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(m_prompt.deliveries[0].status, DeliveryStatus::Received);
    assert_eq!(
        m_prompt.deliveries[0].submission_method,
        Some(SubmissionMethod::Prompt)
    );
    assert_eq!(
        m_prompt.deliveries[0].received_turn_id.as_deref(),
        Some("acp-turn-1")
    );
    assert_eq!(presence_pings.lock().unwrap().as_slice(), &["sess-agy"]);

    // 2. Deferred -> reverts to Pending with retry note (NOT Rejected)!
    publish_one("d-defer", "pub-p2").await;
    let c2 = coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(c2.request.delivery_id, "d-defer");
    coord
        .complete(DeliveryOutcome {
            delivery_id: "d-defer".into(),
            target_session_id: "sess-agy".into(),
            kind: DeliveryOutcomeKind::Deferred,
            receipt: None,
            error: Some("等待当前会话轮次结束后投递".into()),
        })
        .await;
    let m_defer = storage
        .find_message("r1", "c1", "m-d-defer")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(m_defer.deliveries[0].status, DeliveryStatus::Pending);
    assert_eq!(
        m_defer.deliveries[0].note.as_deref(),
        Some("等待当前会话轮次结束后投递")
    );

    // 3. Unknown -> DeliveryStatus::Unknown
    publish_one("d-unk", "pub-p3").await;
    let c3 = coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(c3.request.delivery_id, "d-unk");
    coord
        .complete(DeliveryOutcome {
            delivery_id: "d-unk".into(),
            target_session_id: "sess-agy".into(),
            kind: DeliveryOutcomeKind::Unknown,
            receipt: None,
            error: Some(UNCERTAIN_SUBMISSION_ERROR.into()),
        })
        .await;
    let m_unk = storage
        .find_message("r1", "c1", "m-d-unk")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(m_unk.deliveries[0].status, DeliveryStatus::Unknown);

    // 4. Rejected -> DeliveryStatus::Rejected
    publish_one("d-rej", "pub-p4").await;
    let c4 = coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(c4.request.delivery_id, "d-rej");
    coord
        .complete(DeliveryOutcome {
            delivery_id: "d-rej".into(),
            target_session_id: "sess-agy".into(),
            kind: DeliveryOutcomeKind::Rejected,
            receipt: None,
            error: Some("bad input".into()),
        })
        .await;
    let m_rej = storage
        .find_message("r1", "c1", "m-d-rej")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(m_rej.deliveries[0].status, DeliveryStatus::Rejected);

    // 5. StoragePresenceRefresher transitions unmanaged ACP session to Offline once, then is no-op.
    let refresher = StoragePresenceRefresher::new(storage.clone(), Arc::clone(&manager));
    let ev_before = storage.latest_event_id("r1", "c1").await.unwrap();
    refresher.refresh_session("sess-agy").await;
    let member_after = storage
        .find_member("r1", "c1", "a1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(member_after.presence, Presence::Offline);
    let ev_after_first = storage.latest_event_id("r1", "c1").await.unwrap();
    assert!(ev_after_first > ev_before);

    // Second refresh with unchanged presence & activity must NOT write redundant room events.
    refresher.refresh_all(false).await;
    let ev_after_second = storage.latest_event_id("r1", "c1").await.unwrap();
    assert_eq!(ev_after_second, ev_after_first);

    storage.pool().close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn codex_rename_queue_activation_and_observe_reconcile_end_to_end() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let workspace = dir.path().join("ws");
    std::fs::create_dir_all(&workspace).unwrap();
    let state_file = dir.path().join("stub_codex_state.json");
    let stub_script = dir.path().join("stub-codex");

    let sid_main = "11111111-1111-4111-8111-111111111111";
    let sid_unpersisted = "22222222-2222-4222-8222-222222222222";
    let sid_rejected = "33333333-3333-4333-8333-333333333333";

    let initial_state = json!({
        "threads": {
            sid_main: {
                "id": sid_main,
                "modelProvider": "openai",
                "status": { "type": "idle" },
                "name": "Main Thread",
                "preview": "Main Thread",
                "model": "gpt-5.4",
                "cwd": workspace.to_string_lossy(),
                "archived": false,
                "loaded": true,
                "unpersisted": false,
                "queue": [
                    { "id": "qs-act-1", "clientUserMessageId": "cm-act-1" }
                ],
                "items": []
            },
            sid_unpersisted: {
                "id": sid_unpersisted,
                "modelProvider": "openai",
                "status": { "type": "idle" },
                "name": "Fresh Unpersisted",
                "preview": "Fresh Unpersisted",
                "model": "gpt-5.4",
                "cwd": workspace.to_string_lossy(),
                "archived": false,
                "loaded": true,
                "unpersisted": true,
                "queue": [],
                "items": []
            },
            sid_rejected: {
                "id": sid_rejected,
                "modelProvider": "openai",
                "status": { "type": "idle" },
                "name": "Locked Thread",
                "preview": "Locked Thread",
                "model": "gpt-5.4",
                "cwd": workspace.to_string_lossy(),
                "archived": false,
                "loaded": true,
                "rejectRename": true,
                "queue": [],
                "items": []
            }
        },
        "turnSeq": 0
    });
    std::fs::write(&state_file, serde_json::to_string(&initial_state).unwrap()).unwrap();

    let script = format!(
        r#"#!/usr/bin/env python3
import json
import sys
from pathlib import Path

STATE = Path({state_path:?})

if "--version" in sys.argv:
    print("codex-cli 0.99.0")
    raise SystemExit(0)

def load():
    return json.loads(STATE.read_text(encoding="utf-8"))

def save(st):
    STATE.write_text(json.dumps(st), encoding="utf-8")

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}
    if method == "initialized" or req_id is None:
        continue
    st = load()
    threads = st["threads"]
    resp = None
    if method == "initialize":
        resp = {{"result": {{"serverInfo": {{"name": "stub-codex"}}}}}}
    elif method == "thread/list":
        want_archived = params.get("archived")
        rows = [
            th
            for th in threads.values()
            if want_archived is None or bool(th.get("archived", False)) == bool(want_archived)
        ]
        resp = {{"result": {{"data": rows, "nextCursor": None}}}}
    elif method == "thread/loaded/list":
        loaded = [tid for tid, th in threads.items() if th.get("loaded")]
        resp = {{"result": {{"data": loaded}}}}
    elif method == "thread/read":
        tid = params.get("threadId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        elif th.get("unpersisted"):
            resp = {{"error": {{"code": -32600, "message": f"no rollout found for thread id {{tid}}"}}}}
        else:
            resp = {{"result": {{"thread": th}}}}
    elif method == "thread/name/set":
        tid = params.get("threadId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        elif th.get("rejectRename"):
            resp = {{"error": {{"code": -32001, "message": "rename forbidden by policy"}}}}
        else:
            th["name"] = params.get("name", th.get("name", ""))
            save(st)
            resp = {{"result": {{}}}}
    elif method == "thread/queue/list":
        tid = params.get("threadId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        else:
            resp = {{"result": {{"data": th.get("queue", []), "nextCursor": None}}}}
    elif method == "thread/queue/start":
        tid = params.get("threadId", "")
        qsid = params.get("queuedSubmissionId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        else:
            queue = th.get("queue", [])
            idx = next((i for i, row in enumerate(queue) if row.get("id") == qsid), None)
            if idx is None:
                resp = {{"error": {{"code": -32002, "message": "queued item not found"}}}}
            else:
                popped = queue.pop(idx)
                st["turnSeq"] = int(st.get("turnSeq", 0)) + 1
                seq = st["turnSeq"]
                turn_id = f"turn-stub-{{seq}}"
                item_id = f"item-stub-{{seq}}"
                th.setdefault("items", []).insert(0, {{
                    "turnId": turn_id,
                    "item": {{
                        "type": "userMessage",
                        "id": item_id,
                        "clientId": popped.get("clientUserMessageId"),
                    }},
                }})
                save(st)
                resp = {{"result": {{"turn": {{"id": turn_id}}}}}}
    elif method == "thread/items/list":
        tid = params.get("threadId", "")
        th = threads.get(tid)
        if th is None:
            resp = {{"error": {{"code": -32000, "message": "thread not found"}}}}
        else:
            resp = {{"result": {{"data": th.get("items", []), "nextCursor": None}}}}
    else:
        resp = {{"result": {{}}}}

    out = {{"jsonrpc": "2.0", "id": req_id}}
    out.update(resp)
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
"#,
        state_path = state_file.to_string_lossy()
    );
    std::fs::write(&stub_script, script).unwrap();
    let mut perms = std::fs::metadata(&stub_script).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&stub_script, perms).unwrap();

    let prefs_path = dir.path().join("prefs.json");
    std::fs::write(
        &prefs_path,
        serde_json::to_string(&json!({
            "agents": {
                "codex": {
                    "path": stub_script.to_string_lossy()
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let prefs = Arc::new(PreferencesStore::new(prefs_path));
    let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
    let manager = Arc::new(RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
        prefs_fn,
    ));
    let adapter = LiveRuntimeAdapter::new(Arc::clone(&manager));

    // 1. LiveRuntimeAdapter::rename_session handles unpersisted loaded thread + error mappings.
    let renamed = adapter
        .rename_session(sid_unpersisted, "Renamed Unpersisted")
        .await
        .expect("unpersisted loaded thread rename must succeed");
    assert_eq!(renamed["id"], sid_unpersisted);
    assert_eq!(renamed["name"], "Renamed Unpersisted");
    assert_eq!(renamed["runtime"], "codex");
    assert_eq!(renamed["canRename"], true);

    let not_found_err = adapter
        .rename_session("99999999-9999-4999-8999-999999999999", "Nope")
        .await
        .unwrap_err();
    assert_eq!(not_found_err.code, "session_not_found");

    let rejected_err = adapter
        .rename_session(sid_rejected, "Blocked")
        .await
        .unwrap_err();
    assert_eq!(rejected_err.code, "session_rename_rejected");
    assert!(rejected_err.message.contains("rename forbidden by policy"));

    // 2. StorageDeliveryCoordinator: complete() auto-activation + observe() queued -> received.
    let db_path = dir.path().join("reconcile.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: workspace.to_string_lossy().to_string(),
            raw_workspace_path: workspace.to_string_lossy().to_string(),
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
            working_path: workspace.to_string_lossy().to_string(),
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
                id: sid_main.into(),
                name: "Main Thread".into(),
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
    storage
        .insert_member(
            "r1",
            "c1",
            &Member {
                id: "u1".into(),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "User".into(),
                initials: "U".into(),
                presence: Presence::Available,
                activity: "online".into(),
                activity_source: "ui".into(),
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
                session_id: Some(sid_main.into()),
                group_id: None,
                name: "CodexBot".into(),
                initials: "CB".into(),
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

    let coord = StorageDeliveryCoordinator::new(storage.clone(), Arc::clone(&manager));
    let presence_pings: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let pings_clone = Arc::clone(&presence_pings);
    coord.set_request_presence(Arc::new(move |sid: &str| {
        pings_clone.lock().unwrap().push(sid.to_string());
    }));

    let mut msg1 = Message {
        id: "m-act-1".into(),
        publication_id: Some("pub-act-1".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "User".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "hello codex".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: "d-act-1".into(),
            target_member_id: "a1".into(),
            target_session_id: sid_main.into(),
            client_message_id: "cm-act-1".into(),
            status: DeliveryStatus::Pending,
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
            delivery_mode: conflua_domain::models::DeliveryMode::Push,
        }],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c1", &mut msg1)
        .await
        .unwrap();

    let claimed = coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .expect("must claim d-act-1");
    assert!(claimed.request.steer_if_active);

    // complete() persists Queued and immediately triggers activate_after_submission().
    coord
        .complete(DeliveryOutcome {
            delivery_id: "d-act-1".into(),
            target_session_id: sid_main.into(),
            kind: DeliveryOutcomeKind::Submitted,
            receipt: Some(DeliveryReceipt {
                submission_id: "qs-act-1".into(),
                method: RtSubmissionMethod::Queue,
                raw: json!({ "id": "qs-act-1", "clientUserMessageId": "cm-act-1" }),
            }),
            error: None,
        })
        .await;

    let after_complete = storage
        .find_message("r1", "c1", "m-act-1")
        .await
        .unwrap()
        .unwrap();
    let d1 = &after_complete.deliveries[0];
    assert_eq!(d1.status, DeliveryStatus::Queued);
    assert!(
        d1.activation_attempted_at.is_some(),
        "complete() must claim one-time queue activation"
    );
    assert_eq!(d1.note.as_deref(), Some(ACTIVATION_REQUESTED_NOTE));
    assert_eq!(presence_pings.lock().unwrap().as_slice(), &[sid_main]);

    // unconfirmed_inputs() reports cm-act-1; observe() reconciles Queued -> Received.
    let unconfirmed = coord.unconfirmed_inputs().await.unwrap();
    assert_eq!(
        unconfirmed.get(sid_main).map(Vec::as_slice),
        Some(["cm-act-1".to_string()].as_slice())
    );

    coord
        .observe(sid_main.into(), vec!["cm-act-1".into()])
        .await;
    let after_observe = storage
        .find_message("r1", "c1", "m-act-1")
        .await
        .unwrap()
        .unwrap();
    let d1_rec = &after_observe.deliveries[0];
    assert_eq!(d1_rec.status, DeliveryStatus::Received);
    assert!(d1_rec.received_at.is_some());
    assert_eq!(d1_rec.received_item_id.as_deref(), Some("item-stub-1"));
    assert_eq!(d1_rec.received_turn_id.as_deref(), Some("turn-stub-1"));
    assert_eq!(presence_pings.lock().unwrap().len(), 2);
    assert!(coord.unconfirmed_inputs().await.unwrap().is_empty());

    // 3. Unknown -> Queued (via observe_queue) -> busy cooldown -> idle check_activation -> Received.
    let mut st: Value =
        serde_json::from_str(&std::fs::read_to_string(&state_file).unwrap()).unwrap();
    st["threads"][sid_main]["status"] = json!({ "type": "active" });
    st["threads"][sid_main]["queue"] =
        json!([{ "id": "qs-unk-2", "clientUserMessageId": "cm-unk-2" }]);
    std::fs::write(&state_file, serde_json::to_string(&st).unwrap()).unwrap();

    let mut msg2 = Message {
        id: "m-unk-2".into(),
        publication_id: Some("pub-unk-2".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "User".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "uncertain codex".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: "d-unk-2".into(),
            target_member_id: "a1".into(),
            target_session_id: sid_main.into(),
            client_message_id: "cm-unk-2".into(),
            status: DeliveryStatus::Unknown,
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
            error: Some(UNCERTAIN_SUBMISSION_ERROR.into()),
            submission_method: None,
            steered_turn_id: None,
            delivery_mode: conflua_domain::models::DeliveryMode::Push,
        }],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c1", &mut msg2)
        .await
        .unwrap();

    // observe() recovers Unknown -> Queued via thread/queue/list.
    coord
        .observe(sid_main.into(), vec!["cm-unk-2".into()])
        .await;
    let d2_queued = storage
        .find_message("r1", "c1", "m-unk-2")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(d2_queued.deliveries[0].status, DeliveryStatus::Queued);
    assert_eq!(
        d2_queued.deliveries[0].queued_submission_id.as_deref(),
        Some("qs-unk-2")
    );

    // claim_activation claims d-unk-2 once and enforces cooldown on immediate repeat.
    let act_work = coord
        .claim_activation(&HashSet::new())
        .await
        .unwrap()
        .expect("must claim queued activation candidate");
    assert_eq!(act_work.delivery_id, "d-unk-2");
    assert!(
        coord
            .claim_activation(&HashSet::new())
            .await
            .unwrap()
            .is_none(),
        "cooldown must prevent tight-loop activation checks while session is busy"
    );

    // check_activation while session is active writes QUEUED_NOTE without claiming activation.
    coord.check_activation(act_work).await;
    let d2_busy = storage
        .find_message("r1", "c1", "m-unk-2")
        .await
        .unwrap()
        .unwrap();
    assert!(d2_busy.deliveries[0].activation_attempted_at.is_none());
    assert_eq!(d2_busy.deliveries[0].note.as_deref(), Some(QUEUED_NOTE));

    // Once session turns idle and cooldown elapses, claim_activation + check_activation fires!
    st["threads"][sid_main]["status"] = json!({ "type": "idle" });
    std::fs::write(&state_file, serde_json::to_string(&st).unwrap()).unwrap();
    coord.activation_checked_at.lock().unwrap().clear();

    let act_work_2 = coord
        .claim_activation(&HashSet::new())
        .await
        .unwrap()
        .expect("must claim activation after cooldown");
    coord.check_activation(act_work_2).await;
    let d2_act = storage
        .find_message("r1", "c1", "m-unk-2")
        .await
        .unwrap()
        .unwrap();
    assert!(d2_act.deliveries[0].activation_attempted_at.is_some());
    assert_eq!(
        d2_act.deliveries[0].note.as_deref(),
        Some(ACTIVATION_REQUESTED_NOTE)
    );

    // Final observe() confirms d-unk-2 as Received.
    coord
        .observe(sid_main.into(), vec!["cm-unk-2".into()])
        .await;
    let d2_rec = storage
        .find_message("r1", "c1", "m-unk-2")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(d2_rec.deliveries[0].status, DeliveryStatus::Received);
    assert_eq!(
        d2_rec.deliveries[0].received_item_id.as_deref(),
        Some("item-stub-2")
    );
    assert_eq!(
        d2_rec.deliveries[0].received_turn_id.as_deref(),
        Some("turn-stub-2")
    );

    manager.shutdown().await;
    storage.pool().close().await;
}

#[test]
fn project_delivery_content_and_images_enforces_sandbox_and_rewrites_managed_urls() {
    let dir = tempfile::tempdir().unwrap();
    let images_root = dir.path().join("rooms");
    let ws = dir.path().join("ws");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&outside).unwrap();

    let room_id = "0SPG4GVGC02Y3";
    let channel_id = "0SPG4GVGG03HG";
    let mut png_bytes = Vec::new();
    image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_pixel(1, 1, image::Rgba([255, 0, 0, 255]))
        .write_to(
            &mut std::io::Cursor::new(&mut png_bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    let store = LocalImageStore::new(
        &images_root,
        Some(channel_id.into()),
        DEFAULT_MAX_IMAGE_BYTES,
    )
    .unwrap();
    let saved = store.save(room_id, &png_bytes).unwrap();
    std::fs::write(ws.join("shot.png"), &png_bytes).unwrap();
    std::fs::write(ws.join("vector.svg"), b"<svg/>").unwrap();
    std::fs::write(outside.join("secret.png"), &png_bytes).unwrap();

    let managed_url = format!("/api/channel/{channel_id}/image/{}", saved.id);
    let content = format!(
        "![m1]({managed_url}) ![m2]({managed_url}) ![ok](shot.png) \
         ![dup](shot.png) ![svg](vector.svg) ![esc](../outside/secret.png) \
         ![enc](%2e%2e/outside/secret.png) `![code](shot.png)`"
    );

    let (projected, images) = project_delivery_content_and_images(
        Some(&images_root),
        room_id,
        channel_id,
        &content,
        &ws.to_string_lossy(),
    );
    assert!(!projected.contains(&managed_url));
    assert!(projected.contains(&format!("/{}.png", saved.id)));
    assert!(!projected.contains(r"\\?\"));
    assert_eq!(
        images.len(),
        2,
        "expected managed + shot.png only: {images:?}"
    );
    assert!(images[0].path.ends_with(&format!("/{}.png", saved.id)));
    assert!(images[1].path.ends_with("/shot.png"));
    assert_eq!(images[0].media_type, "image/png");
    assert_eq!(images[1].media_type, "image/png");
}

#[tokio::test]
async fn coordinator_skips_pull_and_external_and_defers_external_collision_without_spawn() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("collision-guard.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "Room".into(),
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

    let ext_sid = "0194f1c1-1111-7000-8000-000000000101";
    let managed_collide_sid = "0194f1c1-1111-7000-8000-000000000102";
    for (sid, mid, mode) in [
        (ext_sid, "m-ext", HostingMode::External),
        (managed_collide_sid, "m-collide", HostingMode::Managed),
    ] {
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: sid.into(),
                    name: mid.into(),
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
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some(sid.into()),
                    group_id: None,
                    name: mid.into(),
                    initials: "AG".into(),
                    presence: Presence::Available,
                    activity: if mode == HostingMode::External {
                        "外部会话待拉取".into()
                    } else {
                        "idle".into()
                    },
                    activity_source: "antigravity".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: mode,
                    last_external_seen_at: None,
                },
            )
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
                hosting_mode: HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    // Publish a pull delivery for m-ext -> must NEVER be claimed by coordinator.
    let mut pull_msg = Message {
        id: new_tsid(),
        publication_id: Some("pub-pull".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "@m-ext ping".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["m-ext".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["m-ext".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: "d-pull".into(),
            target_member_id: "m-ext".into(),
            target_session_id: ext_sid.into(),
            client_message_id: "cm-pull".into(),
            status: DeliveryStatus::Queued,
            updated_at: now,
            deleted_at: None,
            queued_at: Some(now),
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
            delivery_mode: DeliveryMode::Pull,
        }],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c1", &mut pull_msg)
        .await
        .unwrap();

    let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));
    let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
    let cfg = RuntimeManagerConfig::new("http://127.0.0.1:9081", dir.path().to_path_buf());
    let manager = Arc::new(RuntimeManager::new(cfg, prefs_fn));
    let tracker = ExternalSessionTracker::default();
    let coord = StorageDeliveryCoordinator::new(storage.clone(), Arc::clone(&manager))
        .with_external_sessions(tracker.clone());

    assert!(coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .is_none());

    // Publish a managed push delivery for m-collide, but mark its session recently active
    // in ExternalSessionTracker -> submit() must defer WITHOUT invoking manager.deliver()!
    tracker.mark_seen(managed_collide_sid);
    let mut collide_msg = Message {
        id: new_tsid(),
        publication_id: Some("pub-collide".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "@m-collide ping".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["m-collide".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["m-collide".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: "d-collide".into(),
            target_member_id: "m-collide".into(),
            target_session_id: managed_collide_sid.into(),
            client_message_id: "cm-collide".into(),
            status: DeliveryStatus::Pending,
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
    };
    storage
        .publish_message_atomic("r1", "c1", &mut collide_msg)
        .await
        .unwrap();

    let claimed = coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .expect("managed delivery should be claimed before submit guard");
    let outcome = coord
        .submit(claimed)
        .await
        .expect("collision guard must return Deferred outcome");
    assert_eq!(outcome.kind, DeliveryOutcomeKind::Deferred);
    assert_eq!(
        outcome.error.as_deref(),
        Some(EXTERNAL_SESSION_COLLISION_NOTE)
    );

    coord.complete(outcome).await;
    let reloaded = storage
        .find_message("r1", "c1", &collide_msg.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reloaded.deliveries[0].status, DeliveryStatus::Pending);
    assert_eq!(
        reloaded.deliveries[0].note.as_deref(),
        Some(EXTERNAL_SESSION_COLLISION_NOTE)
    );

    // StoragePresenceRefresher must skip external members and NOT overwrite them to Offline.
    let refresher = StoragePresenceRefresher::new(storage.clone(), Arc::clone(&manager));
    refresher.refresh_all(true).await;
    refresher.refresh_session(ext_sid).await;
    let ext_after = storage
        .find_member("r1", "c1", "m-ext")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ext_after.presence, Presence::Available);
    assert_eq!(ext_after.activity, "外部会话待拉取");
}

#[tokio::test]
async fn start_live_runtimes_shares_external_session_tracker_with_app_state() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("shared-tracker.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));

    let (adapter, handle) = start_live_runtimes_with_schema(
        "http://127.0.0.1:9081",
        dir.path().to_path_buf(),
        storage.clone(),
        prefs,
        None,
    );
    let state = crate::state::AppState::new(
        crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
        storage,
    )
    .unwrap()
    .with_runtime_adapter(adapter.clone());

    let sid = "0194f1c1-1111-7000-8000-000000000777";
    state.external_sessions.mark_seen(sid);
    assert!(adapter.external_sessions().is_recently_active(sid));

    handle.shutdown().await;
}

#[test]
fn resolve_sqlite_dispatch_lock_path_prefers_actual_db_path() {
    let user_root = std::path::Path::new("/tmp/dev-data");
    let custom_db = std::path::Path::new("/tmp/dev-data/conflua.db");
    assert_eq!(
        resolve_sqlite_dispatch_lock_path(user_root, Some(custom_db)),
        custom_db.to_path_buf()
    );
    assert_eq!(
        resolve_sqlite_dispatch_lock_path(user_root, None),
        user_root.join("data").join("conflua.db")
    );
}

#[tokio::test]
async fn storage_delivery_coordinator_forwards_cross_channel_sender_channel_id() {
    use conflua_domain::models::{
        Channel, ChannelStatus, HostingMode, Member, MemberKind, Presence, Room, Session,
        WorkspaceKind,
    };
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;

    let dir = tempdir().unwrap();
    let db = dir.path().join("cross_coord.db");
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
    for (cid, name, is_default) in [("c1", "main", true), ("c2", "wt-1", false)] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: "r1".into(),
                name: name.into(),
                description: String::new(),
                working_path: ws.clone(),
                is_default,
                status: ChannelStatus::Active,
                workspace_kind: if is_default {
                    WorkspaceKind::Existing
                } else {
                    WorkspaceKind::Worktree
                },
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();
    }
    for sid in ["s1", "s2"] {
        storage
            .upsert_session(
                "r1",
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
            "r1",
            "c1",
            &Member {
                id: "m1".into(),
                kind: MemberKind::Agent,
                session_id: Some("s1".into()),
                group_id: None,
                name: "产品".into(),
                initials: "产".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "codex".into(),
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
            "r1",
            "c2",
            &Member {
                id: "m2".into(),
                kind: MemberKind::Agent,
                session_id: Some("s2".into()),
                group_id: None,
                name: "实现".into(),
                initials: "实".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "codex".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let mut msg = Message {
        id: new_tsid(),
        publication_id: Some("pub-cross-coord".into()),
        seq: 0,
        sender_id: "m1".into(),
        sender_name: "产品".into(),
        sender_channel_id: Some("c1".into()),
        sender_channel_name: Some("main".into()),
        content: "请认领任务".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["m2".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["m2".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: new_tsid(),
            target_member_id: "m2".into(),
            target_session_id: "s2".into(),
            client_message_id: "cm-cross-coord".into(),
            status: DeliveryStatus::Pending,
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
            delivery_mode: conflua_domain::models::DeliveryMode::Push,
        }],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c2", &mut msg)
        .await
        .unwrap();

    let prefs = Arc::new(PreferencesStore::new(dir.path().join("prefs.json")));
    let prefs_fn = Arc::new(move || prefs.load().unwrap_or_default());
    let manager = Arc::new(RuntimeManager::new(
        RuntimeManagerConfig::new("http://127.0.0.1:0", dir.path().to_path_buf()),
        prefs_fn,
    ));
    let coord = StorageDeliveryCoordinator::new(storage.clone(), manager);
    let claimed = coord
        .claim_delivery(&HashSet::new())
        .await
        .unwrap()
        .expect("must claim cross-channel delivery");
    assert_eq!(claimed.request.channel_id, "c2");
    assert_eq!(claimed.request.sender_channel_id.as_deref(), Some("c1"));
    assert_eq!(
        claimed.request.render_text(),
        "请认领任务\n\nchannelId:c2 messageSeq:1 sender:产品（m1） senderChannelId:c1 recipient:实现（m2）"
    );
}
