use std::collections::HashSet;

use chrono::{Duration, Utc};
use conflua_domain::models::{
    CapabilityReference, Channel, ChannelStatus, Delivery, DeliveryStatus, Member,
    MemberContextQuery, MemberGroup, MemberKind, Message, MessageGroupMention, Presence, Room,
    Session, SubmissionMethod, Task, TaskStatus, WorkspaceKind,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::{
    migrate_sqlite, open_sqlite_pool, DbPool, MessageFilter, PublishOutcome, Storage,
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
};
use tempfile::tempdir;

async fn setup_storage() -> (tempfile::TempDir, Storage) {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("conflua.db");
    let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 4)
        .await
        .unwrap();
    migrate_sqlite(&pool).await.unwrap();
    (dir, Storage::new(DbPool::Sqlite(pool)))
}

#[tokio::test]
async fn full_16_table_crud_constraints_search_and_dag() {
    let (_dir, storage) = setup_storage().await;
    let now = Utc::now();

    // 1. Room CRUD + unique workspace constraint
    let room_id = new_tsid();
    let room = Room {
        id: room_id.clone(),
        name: "Demo".into(),
        workspace_path: "/tmp/demo-ws".into(),
        raw_workspace_path: "/tmp/demo-ws".into(),
        description: "desc".into(),
        created_at: Some(now),
        archived_at: None,
        repository_key: None,
        room_kind: conflua_domain::models::RoomKind::Project,
    };
    storage.insert_room(&room).await.unwrap();
    assert_eq!(storage.list_rooms().await.unwrap().len(), 1);
    assert_eq!(storage.get_room(&room_id).await.unwrap().name, "Demo");

    let dup_room = Room {
        id: new_tsid(),
        ..room.clone()
    };
    assert_eq!(
        storage.insert_room(&dup_room).await.unwrap_err().code,
        "resource_conflict"
    );

    // 2. Channel CRUD
    let chan_id = new_tsid();
    let channel = Channel {
        id: chan_id.clone(),
        room_id: room_id.clone(),
        name: "main".into(),
        description: "".into(),
        working_path: "/tmp/demo-ws".into(),
        is_default: true,
        status: ChannelStatus::Active,
        workspace_kind: WorkspaceKind::Existing,
        branch: None,
        base_branch: Some("main".into()),
        base_commit: None,
        created_at: Some(now),
        archived_at: None,
    };
    storage.insert_channel(&channel).await.unwrap();
    assert_eq!(
        storage
            .list_channels(&room_id, Some("active"))
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        storage
            .get_channel(&chan_id)
            .await
            .unwrap()
            .base_branch
            .as_deref(),
        Some("main")
    );

    // 3. Session upsert
    let sess = Session {
        id: "sess-001".into(),
        name: "Worker".into(),
        provider: "openai".into(),
        runtime: "codex".into(),
        model: Some("gpt-5".into()),
        reasoning_effort: None,
        presence: Presence::Available,
        observed_at: Some(now),
        can_rename: true,
    };
    storage.upsert_session(&room_id, &sess).await.unwrap();
    assert_eq!(storage.list_sessions(&room_id).await.unwrap().len(), 1);

    // 4. MemberGroup & Members (human + agent) + foreign key enforcement
    let grp_id = new_tsid();
    let grp = MemberGroup {
        id: grp_id.clone(),
        room_id: room_id.clone(),
        channel_id: chan_id.clone(),
        name: "Backend".into(),
        parent_group_id: None,
        deleted_at: None,
    };
    storage.insert_member_group(&grp).await.unwrap();
    assert_eq!(
        storage
            .list_member_groups(&room_id, &chan_id)
            .await
            .unwrap()
            .len(),
        1
    );

    let human_id = new_tsid();
    let agent_id = new_tsid();
    let human = Member {
        id: human_id.clone(),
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
    };
    let agent = Member {
        id: agent_id.clone(),
        kind: MemberKind::Agent,
        session_id: Some("sess-001".into()),
        group_id: Some(grp_id.clone()),
        name: "Dev".into(),
        initials: "DE".into(),
        presence: Presence::Available,
        activity: "ready".into(),
        activity_source: "codex".into(),
        observed_at: Some(now),
        deleted_at: None,
        hosting_mode: conflua_domain::models::HostingMode::Managed,
        last_external_seen_at: None,
    };
    storage
        .insert_member(&room_id, &chan_id, &human)
        .await
        .unwrap();
    storage
        .insert_member(&room_id, &chan_id, &agent)
        .await
        .unwrap();
    assert_eq!(
        storage
            .list_members(&room_id, &chan_id, false)
            .await
            .unwrap()
            .len(),
        2
    );

    // Foreign key violation on bad channel
    let bad_member = Member {
        id: new_tsid(),
        session_id: None,
        name: "Ghost".into(),
        ..agent.clone()
    };
    assert_eq!(
        storage
            .insert_member(&room_id, "missing-chan", &bad_member)
            .await
            .unwrap_err()
            .code,
        "foreign_key_violation"
    );

    // 5. Messages + mentions + group_mentions + recipients + deliveries + advanced search
    let m1_id = new_tsid();
    let m2_id = new_tsid();
    let d1_id = new_tsid();
    let msg1 = Message {
        id: m1_id.clone(),
        publication_id: Some("pub-1".into()),
        seq: storage.next_message_seq(&room_id, &chan_id).await.unwrap(),
        sender_id: human_id.clone(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "Progress is 100%_complete!".into(),
        capabilities: vec![CapabilityReference::Skill {
            id: "flow".into(),
            name: "Flow".into(),
        }],
        mentioned_member_ids: vec![agent_id.clone()],
        mentioned_group_ids: vec![grp_id.clone()],
        group_mentions: vec![MessageGroupMention {
            group_id: grp_id.clone(),
            name: "Backend".into(),
        }],
        recipient_ids: vec![agent_id.clone()],
        reply_to_message_id: None,
        created_at: now - Duration::seconds(60),
        deliveries: vec![Delivery {
            id: d1_id.clone(),
            target_member_id: agent_id.clone(),
            target_session_id: "sess-001".into(),
            client_message_id: "cm-1".into(),
            status: DeliveryStatus::Pending,
            updated_at: now - Duration::seconds(60),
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
        .insert_message(&room_id, &chan_id, &msg1)
        .await
        .unwrap();

    let msg2 = Message {
        id: m2_id.clone(),
        publication_id: Some("pub-2".into()),
        seq: storage.next_message_seq(&room_id, &chan_id).await.unwrap(),
        sender_id: human_id.clone(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "Normal followup message".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![agent_id.clone()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![agent_id.clone()],
        reply_to_message_id: Some(m1_id.clone()),
        created_at: now,
        deliveries: vec![],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .insert_message(&room_id, &chan_id, &msg2)
        .await
        .unwrap();

    assert_eq!(storage.count_messages(&room_id, &chan_id).await.unwrap(), 2);
    assert!(storage
        .find_publication(&room_id, &chan_id, &human_id, "pub-1")
        .await
        .unwrap()
        .is_some());

    // Literal LIKE escaping for `%` and `_`
    let lit = storage
        .select_message_window(
            &room_id,
            &chan_id,
            &MessageFilter {
                keyword: Some("100%_".into()),
                limit: 50,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(lit.len(), 1);
    assert_eq!(lit[0].id, m1_id);
    assert_eq!(lit[0].group_mentions.len(), 1);
    assert_eq!(lit[0].deliveries.len(), 1);

    // seq window filtering
    let after = storage
        .select_message_window(
            &room_id,
            &chan_id,
            &MessageFilter {
                after_seq: Some(1),
                member_id: Some(agent_id.clone()),
                limit: 50,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, m2_id);

    // Delivery update & cancel
    let mut updated_delivery = msg1.deliveries[0].clone();
    updated_delivery.status = DeliveryStatus::Queued;
    updated_delivery.submission_method = Some(SubmissionMethod::Queue);
    updated_delivery.queued_at = Some(now);
    updated_delivery.queued_submission_id = Some("sub-1".into());
    updated_delivery.updated_at = now;
    storage
        .update_delivery(&room_id, &chan_id, &updated_delivery)
        .await
        .unwrap();
    assert_eq!(
        storage
            .count_active_deliveries(&room_id, &chan_id)
            .await
            .unwrap(),
        1
    );
    let cancelled = storage
        .cancel_unfinished_deliveries_for_message(&room_id, &chan_id, &m1_id, now)
        .await
        .unwrap();
    assert_eq!(cancelled, 1);
    assert_eq!(
        storage
            .count_active_deliveries(&room_id, &chan_id)
            .await
            .unwrap(),
        0
    );

    // 6. Tasks + task_dependencies + DAG cycle rejection + reparent on delete
    let t1_id = new_tsid();
    let t2_id = new_tsid();
    let t3_id = new_tsid();
    let mut t1 = Task {
        id: t1_id.clone(),
        room_id: room_id.clone(),
        channel_id: chan_id.clone(),
        seq: storage.next_task_seq(&room_id, &chan_id).await.unwrap(),
        parent_task_id: None,
        depends_on_task_ids: vec![],
        title: "Root task".into(),
        description: Some("root".into()),
        status: TaskStatus::Todo,
        assignee_member_id: Some(agent_id.clone()),
        created_by_member_id: Some(human_id.clone()),
        note: None,
        source_message_seq: Some(1),
        created_at: now,
        updated_at: now,
        started_at: None,
        finished_at: None,
    };
    t1.apply_status_timing(TaskStatus::InProgress, now);
    storage.save_task(&t1).await.unwrap();

    let t2 = Task {
        id: t2_id.clone(),
        seq: storage.next_task_seq(&room_id, &chan_id).await.unwrap(),
        parent_task_id: Some(t1_id.clone()),
        depends_on_task_ids: vec![t1_id.clone()],
        title: "Child task".into(),
        ..t1.clone()
    };
    storage.save_task(&t2).await.unwrap();

    let t3 = Task {
        id: t3_id.clone(),
        seq: storage.next_task_seq(&room_id, &chan_id).await.unwrap(),
        parent_task_id: Some(t2_id.clone()),
        depends_on_task_ids: vec![t2_id.clone()],
        title: "Grandchild task".into(),
        ..t1.clone()
    };
    storage.save_task(&t3).await.unwrap();

    // Introduce indirect cycle t1 -> t3
    let mut t1_cyc = t1.clone();
    t1_cyc.depends_on_task_ids = vec![t3_id.clone()];
    assert_eq!(
        storage.save_task(&t1_cyc).await.unwrap_err().code,
        "task_dependency_cycle"
    );

    // Deleting t2 reparents t3 under t1 and removes incident edges
    storage
        .delete_task(&room_id, &chan_id, &t2_id, now)
        .await
        .unwrap();
    let remaining = storage.list_tasks(&room_id, &chan_id).await.unwrap();
    assert_eq!(remaining.len(), 2);
    let t3_after = remaining.iter().find(|t| t.id == t3_id).unwrap();
    assert_eq!(t3_after.parent_task_id.as_deref(), Some(t1_id.as_str()));
    assert!(t3_after.depends_on_task_ids.is_empty());

    // 7. Room events
    let eid = storage
        .append_room_event(&room_id, &chan_id, "message", &m1_id, Some(&m1_id))
        .await
        .unwrap();
    assert_eq!(
        storage.latest_event_id(&room_id, &chan_id).await.unwrap(),
        eid
    );
    let evs = storage
        .list_room_events_after(&room_id, &chan_id, 0, 50)
        .await
        .unwrap();
    assert_eq!(evs.len(), 3);
    assert_eq!(evs[0].kind, "room");
    assert_eq!(evs[1].kind, "delivery");
    assert_eq!(evs[2].kind, "message");

    // 8. Member context queries
    storage
        .record_context_query(&MemberContextQuery {
            id: new_tsid(),
            room_id: room_id.clone(),
            channel_id: chan_id.clone(),
            member_id: agent_id.clone(),
            message_id: None,
            keyword: Some("100".into()),
            before_seq: None,
            after_seq: None,
            page_limit: 50,
            provided_at: now,
            message_ids: vec![m1_id.clone(), m2_id.clone()],
        })
        .await
        .unwrap();

    // 9. Unit of work rollback check
    let uow = storage.begin_uow().await.unwrap();
    uow.rollback().await.unwrap();

    storage.pool().close().await;
}

#[tokio::test]
async fn opens_existing_migrated_sqlite_db_directly() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("legacy.db");

    // First session creates & populates DB
    {
        let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
            .await
            .unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        storage
            .insert_room(&Room {
                id: new_tsid(),
                name: "Persisted".into(),
                workspace_path: "/tmp/persisted".into(),
                raw_workspace_path: "/tmp/persisted".into(),
                description: "".into(),
                created_at: Some(Utc::now()),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
        storage.pool().close().await;
    }

    // Second session opens existing DB directly (idempotent migrate) and reads row
    let pool = open_sqlite_pool(Some(&db_path), DEFAULT_SQLITE_BUSY_TIMEOUT_MS, 2)
        .await
        .unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let rooms = storage.list_rooms().await.unwrap();
    assert_eq!(rooms.len(), 1);
    assert_eq!(rooms[0].name, "Persisted");
    storage.pool().close().await;
}

async fn setup_channel_fixture(storage: &Storage) -> (String, String, String, String, String) {
    let now = Utc::now();
    let room_id = new_tsid();
    let chan_id = new_tsid();
    let human_id = new_tsid();
    let agent_id = new_tsid();
    let session_id = format!("sess-{}", new_tsid());

    storage
        .insert_room(&Room {
            id: room_id.clone(),
            name: "ConcurrentRoom".into(),
            workspace_path: format!("/tmp/ws-{room_id}"),
            raw_workspace_path: format!("/tmp/ws-{room_id}"),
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
            id: chan_id.clone(),
            room_id: room_id.clone(),
            name: "main".into(),
            description: String::new(),
            working_path: format!("/tmp/ws-{room_id}"),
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
            &room_id,
            &Session {
                id: session_id.clone(),
                name: "Agent Session".into(),
                provider: "openai".into(),
                runtime: "codex".into(),
                model: Some("gpt-5".into()),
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
            &chan_id,
            &Member {
                id: human_id.clone(),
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
            &room_id,
            &chan_id,
            &Member {
                id: agent_id.clone(),
                kind: MemberKind::Agent,
                session_id: Some(session_id.clone()),
                group_id: None,
                name: "Worker".into(),
                initials: "WO".into(),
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

    (room_id, chan_id, human_id, agent_id, session_id)
}

#[tokio::test]
async fn dispatch_leases_acquire_exclusivity_renew_expiry_takeover_and_release() {
    let (_dir, storage) = setup_storage().await;

    // Acquire and reject competing owner
    assert!(storage
        .acquire_dispatch_lease("dispatch", "owner-1", 30.0)
        .await
        .unwrap());
    assert!(!storage
        .acquire_dispatch_lease("dispatch", "owner-2", 30.0)
        .await
        .unwrap());

    // Owner 1 renews and re-acquires cleanly; owner 2 cannot renew
    assert!(storage
        .renew_dispatch_lease("dispatch", "owner-1", 30.0)
        .await
        .unwrap());
    assert!(!storage
        .renew_dispatch_lease("dispatch", "owner-2", 30.0)
        .await
        .unwrap());

    // Non-owner release does not evict owner 1
    storage
        .release_dispatch_lease("dispatch", "owner-2")
        .await
        .unwrap();
    assert!(storage
        .renew_dispatch_lease("dispatch", "owner-1", 30.0)
        .await
        .unwrap());

    // Short TTL expires and allows owner 2 to take over
    assert!(storage
        .acquire_dispatch_lease("dispatch", "owner-1", 0.02)
        .await
        .unwrap());
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    assert!(!storage
        .renew_dispatch_lease("dispatch", "owner-1", 30.0)
        .await
        .unwrap());
    assert!(storage
        .acquire_dispatch_lease("dispatch", "owner-2", 30.0)
        .await
        .unwrap());

    // Idempotent release lets owner 1 re-acquire
    storage
        .release_dispatch_lease("dispatch", "owner-2")
        .await
        .unwrap();
    storage
        .release_dispatch_lease("dispatch", "owner-2")
        .await
        .unwrap();
    assert!(storage
        .acquire_dispatch_lease("dispatch", "owner-1", 30.0)
        .await
        .unwrap());

    storage.pool().close().await;
}

#[tokio::test]
async fn publish_message_atomic_handles_concurrent_seqs_events_and_publication_idempotency() {
    let (_dir, storage) = setup_storage().await;
    let (room_id, chan_id, human_id, agent_id, _) = setup_channel_fixture(&storage).await;

    // 1. Concurrent distinct publications assign contiguous 1..=12 seqs + matching room_events
    let total = 12usize;
    let mut handles = Vec::with_capacity(total);
    for idx in 0..total {
        let st = storage.clone();
        let rid = room_id.clone();
        let cid = chan_id.clone();
        let hid = human_id.clone();
        let aid = agent_id.clone();
        handles.push(tokio::spawn(async move {
            let now = Utc::now();
            let mut msg = Message {
                id: new_tsid(),
                publication_id: Some(format!("pub-uniq-{idx}")),
                seq: 0,
                sender_id: hid,
                sender_name: "用户".into(),
                sender_channel_id: None,
                sender_channel_name: None,
                content: format!("hello #{idx}"),
                capabilities: vec![],
                mentioned_member_ids: vec![aid.clone()],
                mentioned_group_ids: vec![],
                group_mentions: vec![],
                recipient_ids: vec![aid],
                reply_to_message_id: None,
                created_at: now,
                deliveries: vec![],
                message_kind: conflua_domain::models::MessageKind::Chat,
                direct_meta: None,
            };
            st.publish_message_atomic(&rid, &cid, &mut msg)
                .await
                .unwrap()
        }));
    }
    let mut seqs = Vec::with_capacity(total);
    for h in handles {
        match h.await.unwrap() {
            PublishOutcome::Created(m) => seqs.push(m.seq),
            PublishOutcome::Existing(m) => panic!("unexpected duplicate for {}", m.id),
        }
    }
    seqs.sort();
    assert_eq!(seqs, (1..=total as i64).collect::<Vec<_>>());

    let events = storage
        .list_room_events_after(&room_id, &chan_id, 0, 50)
        .await
        .unwrap();
    assert_eq!(events.len(), total);
    assert!(events.iter().all(|e| e.kind == "message"));

    // 2. Concurrent duplicate publication_id produces exactly one Created and N-1 Existing
    let dup_workers = 8usize;
    let mut dup_handles = Vec::with_capacity(dup_workers);
    for _ in 0..dup_workers {
        let st = storage.clone();
        let rid = room_id.clone();
        let cid = chan_id.clone();
        let hid = human_id.clone();
        let aid = agent_id.clone();
        dup_handles.push(tokio::spawn(async move {
            let now = Utc::now();
            let mut msg = Message {
                id: new_tsid(),
                publication_id: Some("pub-same-key".into()),
                seq: 0,
                sender_id: hid,
                sender_name: "用户".into(),
                sender_channel_id: None,
                sender_channel_name: None,
                content: "idempotent payload".into(),
                capabilities: vec![],
                mentioned_member_ids: vec![aid.clone()],
                mentioned_group_ids: vec![],
                group_mentions: vec![],
                recipient_ids: vec![aid],
                reply_to_message_id: None,
                created_at: now,
                deliveries: vec![],
                message_kind: conflua_domain::models::MessageKind::Chat,
                direct_meta: None,
            };
            st.publish_message_atomic(&rid, &cid, &mut msg)
                .await
                .unwrap()
        }));
    }
    let mut created_count = 0usize;
    let mut existing_count = 0usize;
    let mut observed_ids = HashSet::new();
    let mut observed_seqs = HashSet::new();
    for h in dup_handles {
        match h.await.unwrap() {
            PublishOutcome::Created(m) => {
                created_count += 1;
                observed_ids.insert(m.id);
                observed_seqs.insert(m.seq);
            }
            PublishOutcome::Existing(m) => {
                existing_count += 1;
                observed_ids.insert(m.id);
                observed_seqs.insert(m.seq);
            }
        }
    }
    assert_eq!(created_count, 1);
    assert_eq!(existing_count, dup_workers - 1);
    assert_eq!(observed_ids.len(), 1);
    assert_eq!(observed_seqs.into_iter().collect::<Vec<_>>(), vec![13]);
    assert_eq!(
        storage
            .list_room_events_after(&room_id, &chan_id, 0, 50)
            .await
            .unwrap()
            .len(),
        total + 1
    );

    storage.pool().close().await;
}

#[tokio::test]
async fn create_task_atomic_concurrent_seqs_cycle_rejection_and_atomic_clear() {
    let (_dir, storage) = setup_storage().await;
    let (room_id, chan_id, human_id, agent_id, _) = setup_channel_fixture(&storage).await;

    let total = 10usize;
    let mut handles = Vec::with_capacity(total);
    for idx in 0..total {
        let st = storage.clone();
        let rid = room_id.clone();
        let cid = chan_id.clone();
        let hid = human_id.clone();
        let aid = agent_id.clone();
        handles.push(tokio::spawn(async move {
            let now = Utc::now();
            let mut task = Task {
                id: new_tsid(),
                room_id: rid,
                channel_id: cid,
                seq: 0,
                parent_task_id: None,
                depends_on_task_ids: vec![],
                title: format!("Task #{idx}"),
                description: None,
                status: TaskStatus::Todo,
                assignee_member_id: Some(aid),
                created_by_member_id: Some(hid),
                note: None,
                source_message_seq: None,
                created_at: now,
                updated_at: now,
                started_at: None,
                finished_at: None,
            };
            st.create_task_atomic(&mut task).await.unwrap()
        }));
    }
    let mut seqs = Vec::with_capacity(total);
    for h in handles {
        seqs.push(h.await.unwrap().seq);
    }
    seqs.sort();
    assert_eq!(seqs, (1..=total as i64).collect::<Vec<_>>());

    // Build parent/dependency chain root -> mid (done) -> leaf (todo)
    let now = Utc::now();
    let mut root = Task {
        id: new_tsid(),
        room_id: room_id.clone(),
        channel_id: chan_id.clone(),
        seq: 0,
        parent_task_id: None,
        depends_on_task_ids: vec![],
        title: "Root".into(),
        description: None,
        status: TaskStatus::InProgress,
        assignee_member_id: None,
        created_by_member_id: None,
        note: None,
        source_message_seq: None,
        created_at: now,
        updated_at: now,
        started_at: Some(now),
        finished_at: None,
    };
    let root = storage.create_task_atomic(&mut root).await.unwrap();

    let mut mid = Task {
        id: new_tsid(),
        parent_task_id: Some(root.id.clone()),
        depends_on_task_ids: vec![root.id.clone()],
        title: "Mid".into(),
        status: TaskStatus::Done,
        finished_at: Some(now),
        ..root.clone()
    };
    let mid = storage.create_task_atomic(&mut mid).await.unwrap();

    let mut leaf = Task {
        id: new_tsid(),
        parent_task_id: Some(mid.id.clone()),
        depends_on_task_ids: vec![mid.id.clone()],
        title: "Leaf".into(),
        status: TaskStatus::Todo,
        finished_at: None,
        ..root.clone()
    };
    let leaf = storage.create_task_atomic(&mut leaf).await.unwrap();

    // Cycle detection rejects root -> leaf dependency inside single tx
    let mut root_cycle = root.clone();
    root_cycle.depends_on_task_ids = vec![leaf.id.clone()];
    assert_eq!(
        storage.save_task(&root_cycle).await.unwrap_err().code,
        "task_dependency_cycle"
    );

    // Atomic clear of `done` deletes `mid` and reparents `leaf` under `root`
    let cleared = storage
        .clear_tasks_atomic(&room_id, &chan_id, &["done".to_string()], now)
        .await
        .unwrap();
    assert_eq!(cleared, 1);

    let after = storage.list_tasks(&room_id, &chan_id).await.unwrap();
    assert!(after.iter().all(|t| t.id != mid.id));
    let leaf_after = after.iter().find(|t| t.id == leaf.id).unwrap();
    assert_eq!(leaf_after.parent_task_id.as_deref(), Some(root.id.as_str()));
    assert!(leaf_after.depends_on_task_ids.is_empty());

    storage.pool().close().await;
}

#[tokio::test]
async fn pending_delivery_probe_atomic_claim_prevents_double_claim_and_completes_atomically() {
    let (_dir, storage) = setup_storage().await;
    let (room_id, chan_id, human_id, agent_id, session_id) = setup_channel_fixture(&storage).await;
    let empty_excl = HashSet::new();

    // Idle probe returns empty
    assert!(storage
        .list_pending_delivery_channels(&empty_excl)
        .await
        .unwrap()
        .is_empty());

    let now = Utc::now();
    let d1_id = new_tsid();
    let mut msg1 = Message {
        id: new_tsid(),
        publication_id: Some("pub-deliv-1".into()),
        seq: 0,
        sender_id: human_id.clone(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "first task".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![agent_id.clone()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![agent_id.clone()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: d1_id.clone(),
            target_member_id: agent_id.clone(),
            target_session_id: session_id.clone(),
            client_message_id: "cm-d1".into(),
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
    let created1 = match storage
        .publish_message_atomic(&room_id, &chan_id, &mut msg1)
        .await
        .unwrap()
    {
        PublishOutcome::Created(m) => m,
        PublishOutcome::Existing(_) => panic!("expected created"),
    };

    // Second pending delivery on the same session replying to msg1
    let d2_id = new_tsid();
    let mut msg2 = Message {
        id: new_tsid(),
        publication_id: Some("pub-deliv-2".into()),
        seq: 0,
        sender_id: human_id,
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "second task".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![agent_id.clone()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![agent_id.clone()],
        reply_to_message_id: Some(created1.id.clone()),
        created_at: now,
        deliveries: vec![Delivery {
            id: d2_id.clone(),
            target_member_id: agent_id,
            target_session_id: session_id.clone(),
            client_message_id: "cm-d2".into(),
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
        .publish_message_atomic(&room_id, &chan_id, &mut msg2)
        .await
        .unwrap();

    // Probe finds channel; excluding the session filters it out
    assert_eq!(
        storage
            .list_pending_delivery_channels(&empty_excl)
            .await
            .unwrap(),
        vec![(room_id.clone(), chan_id.clone())]
    );
    let excl = HashSet::from([session_id.clone()]);
    assert!(storage
        .list_pending_delivery_channels(&excl)
        .await
        .unwrap()
        .is_empty());

    // 8 concurrent claimers race for the channel; exactly 1 wins d1 and d2 waits while session is submitting
    let mut claim_handles = Vec::new();
    for _ in 0..8 {
        let st = storage.clone();
        let rid = room_id.clone();
        let cid = chan_id.clone();
        claim_handles.push(tokio::spawn(async move {
            st.claim_next_pending_delivery_in_channel(&rid, &cid, &HashSet::new(), Utc::now())
                .await
                .unwrap()
        }));
    }
    let mut winners = Vec::new();
    for h in claim_handles {
        if let Some(row) = h.await.unwrap() {
            winners.push(row);
        }
    }
    assert_eq!(winners.len(), 1);
    let claimed1 = winners.pop().unwrap();
    assert_eq!(claimed1.delivery.id, d1_id);
    assert_eq!(claimed1.delivery.status, DeliveryStatus::Submitting);
    assert_eq!(claimed1.message_seq, 1);
    assert_eq!(claimed1.sender_name, "用户");
    assert_eq!(claimed1.recipient_name, "Worker");
    assert_eq!(claimed1.session_runtime.as_deref(), Some("codex"));
    assert_eq!(claimed1.reply_to_message_seq, None);

    // While d1 is submitting, probe & claim see no eligible work for this busy session
    assert!(storage
        .list_pending_delivery_channels(&empty_excl)
        .await
        .unwrap()
        .is_empty());
    assert!(storage
        .claim_next_pending_delivery_in_channel(&room_id, &chan_id, &empty_excl, Utc::now())
        .await
        .unwrap()
        .is_none());

    // Complete d1 atomically -> updates delivery + appends `delivery` room_event
    let events_before = storage.latest_event_id(&room_id, &chan_id).await.unwrap();
    let mut done_d1 = claimed1.delivery.clone();
    done_d1.status = DeliveryStatus::Received;
    done_d1.received_at = Some(Utc::now());
    done_d1.updated_at = Utc::now();
    storage
        .complete_delivery_atomic(&room_id, &chan_id, &claimed1.message_id, &done_d1)
        .await
        .unwrap();
    let new_events = storage
        .list_room_events_after(&room_id, &chan_id, events_before, 10)
        .await
        .unwrap();
    assert_eq!(new_events.len(), 1);
    assert_eq!(new_events[0].kind, "delivery");
    assert_eq!(new_events[0].entity_id, d1_id);

    // Now d2 becomes claimable and carries reply_to_message_seq == Some(1)
    let claimed2 = storage
        .claim_next_pending_delivery_in_channel(&room_id, &chan_id, &empty_excl, Utc::now())
        .await
        .unwrap()
        .expect("d2 should now be claimable");
    assert_eq!(claimed2.delivery.id, d2_id);
    assert_eq!(claimed2.message_seq, 2);
    assert_eq!(claimed2.reply_to_message_seq, Some(1));

    storage.pool().close().await;
}

#[tokio::test]
async fn channel_message_heads_summary_filters_active_excludes_human_and_reports_active_agents() {
    let (_dir, storage) = setup_storage().await;
    let base_time = Utc::now();

    // Empty database -> empty heads, has_active_agents = false
    let (empty_heads, empty_agents) = storage.list_channel_message_heads_summary().await.unwrap();
    assert!(empty_heads.is_empty());
    assert!(!empty_agents);

    // Room 1 (active) + Room 2 (will be soft-deleted)
    let room1_id = "0001_room_active".to_string();
    let room2_id = "0002_room_deleted".to_string();
    for (rid, ws) in [(&room1_id, "/tmp/ws-r1"), (&room2_id, "/tmp/ws-r2")] {
        storage
            .insert_room(&Room {
                id: rid.clone(),
                name: rid.clone(),
                workspace_path: ws.into(),
                raw_workspace_path: ws.into(),
                description: String::new(),
                created_at: Some(base_time),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
    }

    // Channels in room1: default (created later to test is_default DESC), active_empty (earlier),
    // active_human_only, archived, and deleted.
    let ch_default = "ch_default".to_string();
    let ch_empty = "ch_empty".to_string();
    let ch_human_only = "ch_human_only".to_string();
    let ch_archived = "ch_archived".to_string();
    let ch_deleted = "ch_deleted".to_string();
    let ch_in_deleted_room = "ch_deleted_room".to_string();

    for ch in [
        Channel {
            id: ch_empty.clone(),
            room_id: room1_id.clone(),
            name: "Empty".into(),
            description: String::new(),
            working_path: "/tmp/ws-r1".into(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base_time),
            archived_at: None,
        },
        Channel {
            id: ch_human_only.clone(),
            room_id: room1_id.clone(),
            name: "HumanOnly".into(),
            description: String::new(),
            working_path: "/tmp/ws-r1".into(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base_time + Duration::seconds(1)),
            archived_at: None,
        },
        Channel {
            id: ch_default.clone(),
            room_id: room1_id.clone(),
            name: "默认".into(),
            description: String::new(),
            working_path: "/tmp/ws-r1".into(),
            is_default: true,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base_time + Duration::seconds(10)),
            archived_at: None,
        },
        Channel {
            id: ch_archived.clone(),
            room_id: room1_id.clone(),
            name: "Archived".into(),
            description: String::new(),
            working_path: "/tmp/ws-r1".into(),
            is_default: false,
            status: ChannelStatus::Archived,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base_time + Duration::seconds(2)),
            archived_at: Some(base_time),
        },
        Channel {
            id: ch_deleted.clone(),
            room_id: room1_id.clone(),
            name: "Deleted".into(),
            description: String::new(),
            working_path: "/tmp/ws-r1".into(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base_time + Duration::seconds(3)),
            archived_at: None,
        },
        Channel {
            id: ch_in_deleted_room.clone(),
            room_id: room2_id.clone(),
            name: "默认".into(),
            description: String::new(),
            working_path: "/tmp/ws-r2".into(),
            is_default: true,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base_time),
            archived_at: None,
        },
    ] {
        storage.insert_channel(&ch).await.unwrap();
    }

    // Sessions for agents
    for (rid, sid, presence) in [
        (&room1_id, "sess-offline", Presence::Offline),
        (&room1_id, "sess-archived", Presence::Available),
        (&room1_id, "sess-active", Presence::Busy),
        (&room2_id, "sess-deleted-room", Presence::Available),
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
                    presence,
                    observed_at: Some(base_time),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
    }

    // Members in ch_default: human + offline bound agent + unbound available agent
    let mk_member = |id: &str, kind: MemberKind, sid: Option<&str>, presence: Presence| Member {
        id: id.into(),
        kind,
        session_id: sid.map(str::to_string),
        group_id: None,
        name: id.into(),
        initials: "M".into(),
        presence,
        activity: String::new(),
        activity_source: String::new(),
        observed_at: Some(base_time),
        deleted_at: None,
        hosting_mode: conflua_domain::models::HostingMode::Managed,
        last_external_seen_at: None,
    };
    storage
        .insert_member(
            &room1_id,
            &ch_default,
            &mk_member("human-def", MemberKind::Human, None, Presence::Available),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room1_id,
            &ch_default,
            &mk_member(
                "agent-offline",
                MemberKind::Agent,
                Some("sess-offline"),
                Presence::Offline,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room1_id,
            &ch_default,
            &mk_member(
                "agent-unbound",
                MemberKind::Agent,
                None,
                Presence::Available,
            ),
        )
        .await
        .unwrap();

    // Members in ch_human_only, ch_archived (available agent!), ch_deleted, ch_in_deleted_room
    storage
        .insert_member(
            &room1_id,
            &ch_human_only,
            &mk_member("human-only", MemberKind::Human, None, Presence::Available),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room1_id,
            &ch_archived,
            &mk_member(
                "agent-archived",
                MemberKind::Agent,
                Some("sess-archived"),
                Presence::Available,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room1_id,
            &ch_deleted,
            &mk_member("agent-del-ch", MemberKind::Agent, None, Presence::Available),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room2_id,
            &ch_in_deleted_room,
            &mk_member(
                "agent-del-room",
                MemberKind::Agent,
                Some("sess-deleted-room"),
                Presence::Available,
            ),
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
        content: format!("msg {id}"),
        capabilities: vec![],
        mentioned_member_ids: vec![],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![],
        reply_to_message_id: None,
        created_at: base_time,
        deliveries: vec![],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };

    // ch_default: seq 1 human, seq 2 agent, seq 3 human, seq 4 agent (soft-deleted) -> latest_seq = 2
    storage
        .publish_message_atomic(&room1_id, &ch_default, &mut mk_msg("m1", "human-def"))
        .await
        .unwrap();
    storage
        .publish_message_atomic(&room1_id, &ch_default, &mut mk_msg("m2", "agent-offline"))
        .await
        .unwrap();
    storage
        .publish_message_atomic(&room1_id, &ch_default, &mut mk_msg("m3", "human-def"))
        .await
        .unwrap();
    let mut m4 = mk_msg("m4", "agent-offline");
    storage
        .publish_message_atomic(&room1_id, &ch_default, &mut m4)
        .await
        .unwrap();
    storage
        .mark_message_deleted(&room1_id, &ch_default, "m4", base_time)
        .await
        .unwrap();

    // ch_human_only: seq 1 human only -> latest_seq = 0
    storage
        .publish_message_atomic(&room1_id, &ch_human_only, &mut mk_msg("mh1", "human-only"))
        .await
        .unwrap();

    // Archived channel, deleted channel, and deleted room also have agent messages
    storage
        .publish_message_atomic(
            &room1_id,
            &ch_archived,
            &mut mk_msg("ma1", "agent-archived"),
        )
        .await
        .unwrap();
    storage
        .publish_message_atomic(&room1_id, &ch_deleted, &mut mk_msg("md1", "agent-del-ch"))
        .await
        .unwrap();
    storage
        .publish_message_atomic(
            &room2_id,
            &ch_in_deleted_room,
            &mut mk_msg("mr1", "agent-del-room"),
        )
        .await
        .unwrap();

    // Soft-delete ch_deleted and room2
    storage
        .delete_channel(&room1_id, &ch_deleted, base_time)
        .await
        .unwrap();
    storage.delete_room(&room2_id, base_time).await.unwrap();

    // Active channels returned in exact order: default first, then by created_at ASC;
    // empty & human-only channels present with 0; archived/deleted excluded;
    // has_active_agents is false because active agents in archived/deleted rooms don't count,
    // offline/unbound agents don't count.
    let (heads, has_active_agents) = storage.list_channel_message_heads_summary().await.unwrap();
    assert_eq!(
        heads,
        vec![
            (room1_id.clone(), ch_default.clone(), 2),
            (room1_id.clone(), ch_empty.clone(), 0),
            (room1_id.clone(), ch_human_only.clone(), 0),
        ]
    );
    assert!(!has_active_agents);
    assert_eq!(storage.list_channel_message_heads().await.unwrap(), heads);

    // Add an active bound busy agent in active channel -> has_active_agents flips to true
    storage
        .insert_member(
            &room1_id,
            &ch_empty,
            &mk_member(
                "agent-busy",
                MemberKind::Agent,
                Some("sess-active"),
                Presence::Busy,
            ),
        )
        .await
        .unwrap();
    let (_heads_after, has_active_after) =
        storage.list_channel_message_heads_summary().await.unwrap();
    assert!(has_active_after);

    storage.pool().close().await;
}

#[tokio::test]
async fn external_session_inbox_pull_ack_and_push_dispatch_isolation() {
    use conflua_domain::models::{DeliveryMode, HostingMode};

    let (_dir, storage) = setup_storage().await;
    let now = Utc::now();
    let room_id = new_tsid();
    let ch_active = new_tsid();
    let ch_extra = new_tsid();
    let ch_archived = new_tsid();

    storage
        .insert_room(&Room {
            id: room_id.clone(),
            name: "Inbox Room".into(),
            workspace_path: "/tmp/inbox-room".into(),
            raw_workspace_path: "/tmp/inbox-room".into(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();

    for (cid, name, is_default, status) in [
        (&ch_active, "general", true, ChannelStatus::Active),
        (&ch_extra, "extra", false, ChannelStatus::Active),
        (&ch_archived, "archived", false, ChannelStatus::Archived),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.clone(),
                room_id: room_id.clone(),
                name: name.into(),
                description: String::new(),
                working_path: "/tmp/inbox-room".into(),
                is_default,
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

    for (sid, runtime) in [
        ("0194f1c1-1111-7000-8000-000000000001", "antigravity"),
        ("0194f1c1-1111-7000-8000-000000000002", "codex"),
    ] {
        storage
            .upsert_session(
                &room_id,
                &Session {
                    id: sid.into(),
                    name: sid.into(),
                    provider: runtime.into(),
                    runtime: runtime.into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: runtime == "codex",
                },
            )
            .await
            .unwrap();
    }

    let mk_member =
        |id: &str, kind: MemberKind, sid: Option<&str>, hosting_mode: HostingMode| -> Member {
            Member {
                id: id.into(),
                kind,
                session_id: sid.map(str::to_string),
                group_id: None,
                name: id.into(),
                initials: "MB".into(),
                presence: Presence::Available,
                activity: String::new(),
                activity_source: "antigravity".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode,
                last_external_seen_at: None,
            }
        };

    storage
        .insert_member(
            &room_id,
            &ch_active,
            &mk_member("human-1", MemberKind::Human, None, HostingMode::Managed),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_active,
            &mk_member(
                "ext-lead",
                MemberKind::Agent,
                Some("0194f1c1-1111-7000-8000-000000000001"),
                HostingMode::External,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_active,
            &mk_member(
                "mgr-worker",
                MemberKind::Agent,
                Some("0194f1c1-1111-7000-8000-000000000002"),
                HostingMode::Managed,
            ),
        )
        .await
        .unwrap();

    // Extra active channel has ONLY an external member, plus archived channel has an external member.
    storage
        .insert_member(
            &room_id,
            &ch_extra,
            &mk_member(
                "ext-extra",
                MemberKind::Agent,
                Some("0194f1c1-1111-7000-8000-000000000001"),
                HostingMode::External,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_archived,
            &mk_member("human-arch", MemberKind::Human, None, HostingMode::Managed),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_archived,
            &mk_member(
                "ext-arch",
                MemberKind::Agent,
                Some("0194f1c1-1111-7000-8000-000000000001"),
                HostingMode::External,
            ),
        )
        .await
        .unwrap();

    // Publish 2 pull deliveries for ext-lead + edge-case deliveries on separate messages
    // (unique constraint is per (room, channel, message, target_member)).
    let mut msg1 = Message {
        id: "msg-1".into(),
        publication_id: Some("pub-1".into()),
        seq: 0,
        sender_id: "mgr-worker".into(),
        sender_name: "mgr-worker".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "@ext-lead task 1 done".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["ext-lead".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["ext-lead".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![
            Delivery {
                id: "del-pull-1".into(),
                target_member_id: "ext-lead".into(),
                target_session_id: "0194f1c1-1111-7000-8000-000000000001".into(),
                client_message_id: "cm-pull-1".into(),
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
            },
            // Edge case: even a pending delivery with delivery_mode = pull must be skipped.
            Delivery {
                id: "del-pending-pull-edge".into(),
                target_member_id: "mgr-worker".into(),
                target_session_id: "0194f1c1-1111-7000-8000-000000000002".into(),
                client_message_id: "cm-pending-pull".into(),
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
                delivery_mode: DeliveryMode::Pull,
            },
        ],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic(&room_id, &ch_active, &mut msg1)
        .await
        .unwrap();

    let mut msg_edge = Message {
        id: "msg-edge".into(),
        publication_id: Some("pub-edge".into()),
        seq: 0,
        sender_id: "human-1".into(),
        sender_name: "human-1".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "edge guards".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["ext-lead".into(), "mgr-worker".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["ext-lead".into(), "mgr-worker".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![
            // Edge case: even a pending push delivery targeting an external member must be skipped.
            Delivery {
                id: "del-pending-ext-edge".into(),
                target_member_id: "ext-lead".into(),
                target_session_id: "0194f1c1-1111-7000-8000-000000000001".into(),
                client_message_id: "cm-pending-ext".into(),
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
            },
            // Pull-mode queued codex delivery must NEVER appear in Codex activation/observation.
            Delivery {
                id: "del-codex-pull-queued".into(),
                target_member_id: "mgr-worker".into(),
                target_session_id: "0194f1c1-1111-7000-8000-000000000002".into(),
                client_message_id: "cm-codex-pull".into(),
                status: DeliveryStatus::Queued,
                updated_at: now,
                deleted_at: None,
                queued_at: Some(now),
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: Some("qs-pull".into()),
                receipt: None,
                error: None,
                submission_method: Some(SubmissionMethod::Queue),
                steered_turn_id: None,
                delivery_mode: DeliveryMode::Pull,
            },
        ],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic(&room_id, &ch_active, &mut msg_edge)
        .await
        .unwrap();

    // Background push probes must see ZERO pending deliveries and ZERO codex pull rows.
    assert!(storage
        .list_pending_delivery_channels(&HashSet::new())
        .await
        .unwrap()
        .is_empty());
    assert!(storage
        .claim_next_pending_delivery_in_channel(&room_id, &ch_active, &HashSet::new(), now)
        .await
        .unwrap()
        .is_none());
    assert!(storage
        .list_unconfirmed_codex_inputs()
        .await
        .unwrap()
        .is_empty());
    assert!(storage
        .list_queued_activation_candidates(&HashSet::new(), now)
        .await
        .unwrap()
        .is_empty());
    assert!(!storage
        .claim_activation_atomic(
            &room_id,
            &ch_active,
            "0194f1c1-1111-7000-8000-000000000002",
            "qs-pull",
            Some("cm-codex-pull"),
            now
        )
        .await
        .unwrap());

    // Publish second pull delivery for ext-lead + valid push delivery for mgr-worker.
    let mut msg2 = Message {
        id: "msg-2".into(),
        publication_id: Some("pub-2".into()),
        seq: 0,
        sender_id: "human-1".into(),
        sender_name: "human-1".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "@ext-lead @mgr-worker check in".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["ext-lead".into(), "mgr-worker".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["ext-lead".into(), "mgr-worker".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![
            Delivery {
                id: "del-pull-2".into(),
                target_member_id: "ext-lead".into(),
                target_session_id: "0194f1c1-1111-7000-8000-000000000001".into(),
                client_message_id: "cm-pull-2".into(),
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
            },
            Delivery {
                id: "del-push-managed".into(),
                target_member_id: "mgr-worker".into(),
                target_session_id: "0194f1c1-1111-7000-8000-000000000002".into(),
                client_message_id: "cm-push-managed".into(),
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
            },
        ],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic(&room_id, &ch_active, &mut msg2)
        .await
        .unwrap();

    // Only the managed push delivery is claimable.
    let claimed = storage
        .claim_next_pending_delivery_in_channel(&room_id, &ch_active, &HashSet::new(), now)
        .await
        .unwrap()
        .expect("managed push delivery must be claimed");
    assert_eq!(claimed.delivery.id, "del-push-managed");
    assert_eq!(claimed.delivery.delivery_mode, DeliveryMode::Push);
    assert_eq!(claimed.target_member_hosting_mode, HostingMode::Managed);

    // Inbox pagination & chronological ordering.
    let page1 = storage
        .list_member_inbox(&room_id, &ch_active, "ext-lead", 1, false)
        .await
        .unwrap();
    assert!(page1.has_more);
    assert_eq!(page1.items.len(), 1);
    assert_eq!(page1.items[0].delivery_id, "del-pull-1");
    assert_eq!(page1.items[0].message.seq, msg1.seq);
    assert!(page1.event_id > 0);

    let full = storage
        .list_member_inbox(&room_id, &ch_active, "ext-lead", 50, false)
        .await
        .unwrap();
    assert!(!full.has_more);
    assert_eq!(
        full.items
            .iter()
            .map(|i| i.delivery_id.as_str())
            .collect::<Vec<_>>(),
        vec!["del-pull-1", "del-pull-2"]
    );

    // Empty ack selector rejected with 422 validation_error.
    let bad_ack = storage
        .ack_member_inbox_atomic(&room_id, &ch_active, "ext-lead", &[], None, now)
        .await
        .unwrap_err();
    assert_eq!(bad_ack.code, "validation_error");

    // Ack by delivery_ids transitions to received + emits delivery event; repeat is idempotent.
    let ev_before = storage.latest_event_id(&room_id, &ch_active).await.unwrap();
    let ack1 = storage
        .ack_member_inbox_atomic(
            &room_id,
            &ch_active,
            "ext-lead",
            &["del-pull-1".to_string()],
            None,
            now,
        )
        .await
        .unwrap();
    assert_eq!(ack1.acked_count, 1);
    assert_eq!(ack1.delivery_ids, vec!["del-pull-1"]);
    assert!(ack1.event_id > ev_before);

    let events = storage
        .list_room_events_after(&room_id, &ch_active, ev_before, 20)
        .await
        .unwrap();
    assert!(events
        .iter()
        .any(|e| e.kind == "delivery" && e.entity_id == "del-pull-1"));

    let ack1_dup = storage
        .ack_member_inbox_atomic(
            &room_id,
            &ch_active,
            "ext-lead",
            &["del-pull-1".to_string()],
            None,
            now,
        )
        .await
        .unwrap();
    assert_eq!(ack1_dup.acked_count, 0);
    assert!(ack1_dup.delivery_ids.is_empty());

    // include_acked=false returns only del-pull-2; include_acked=true returns both.
    let unacked = storage
        .list_member_inbox(&room_id, &ch_active, "ext-lead", 50, false)
        .await
        .unwrap();
    assert_eq!(unacked.items.len(), 1);
    assert_eq!(unacked.items[0].delivery_id, "del-pull-2");

    let with_acked = storage
        .list_member_inbox(&room_id, &ch_active, "ext-lead", 50, true)
        .await
        .unwrap();
    assert_eq!(with_acked.items.len(), 2);
    assert_eq!(with_acked.items[0].status, DeliveryStatus::Received);
    assert!(with_acked.items[0].received_at.is_some());

    // Ack remaining via up_to_seq.
    let ack2 = storage
        .ack_member_inbox_atomic(&room_id, &ch_active, "ext-lead", &[], Some(msg2.seq), now)
        .await
        .unwrap();
    assert_eq!(ack2.acked_count, 1);
    assert_eq!(ack2.delivery_ids, vec!["del-pull-2"]);

    // Archived channel: read inbox works, ack rejected with 409 channel_archived.
    let arch_inbox = storage
        .list_member_inbox(&room_id, &ch_archived, "ext-arch", 50, false)
        .await
        .unwrap();
    assert!(arch_inbox.items.is_empty());
    let arch_ack_err = storage
        .ack_member_inbox_atomic(&room_id, &ch_archived, "ext-arch", &[], Some(1), now)
        .await
        .unwrap_err();
    assert_eq!(arch_ack_err.code, "channel_archived");

    // Deleting ch_extra (external-only) returns 0 sessions to close!
    let extra_sids = storage
        .delete_channel_atomic(&room_id, &ch_extra, now, true)
        .await
        .unwrap();
    assert!(extra_sids.is_empty());

    // Clear submitting delivery before room delete, then verify delete_room_atomic returns ONLY
    // the managed session ID (skipping the external session ID).
    let mut done_push = claimed.delivery;
    done_push.status = DeliveryStatus::Received;
    done_push.received_at = Some(now);
    storage
        .complete_delivery_atomic(&room_id, &ch_active, &msg2.id, &done_push)
        .await
        .unwrap();
    let room_sids = storage.delete_room_atomic(&room_id, now).await.unwrap();
    assert_eq!(room_sids, vec!["0194f1c1-1111-7000-8000-000000000002"]);

    storage.pool().close().await;
}

#[tokio::test]
async fn channel_event_broadcast_notifies_post_commit_across_writes() {
    use conflua_domain::models::{DeliveryMode, MemberGroup};
    use std::time::Duration as StdDuration;

    let (_dir, storage) = setup_storage().await;
    assert!(storage.is_sqlite());

    let (room_id, chan_id, human_id, agent_id, session_id) = setup_channel_fixture(&storage).await;
    let storage_clone = storage.clone();
    let mut rx = storage.subscribe_channel_events();

    async fn recv_channel(rx: &mut tokio::sync::broadcast::Receiver<String>) -> String {
        tokio::time::timeout(StdDuration::from_millis(200), rx.recv())
            .await
            .expect("expected post-commit channel notification")
            .expect("broadcast receiver should not fail")
    }

    // 1. publish_message_atomic notifies post-commit and event is immediately readable.
    let now = Utc::now();
    let delivery_id = new_tsid();
    let mut msg = Message {
        id: new_tsid(),
        publication_id: Some("pub-bcast-1".into()),
        seq: 0,
        sender_id: human_id.clone(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "hello broadcast".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![agent_id.clone()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![agent_id.clone()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: delivery_id.clone(),
            target_member_id: agent_id.clone(),
            target_session_id: session_id.clone(),
            client_message_id: "cm-bcast-1".into(),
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
    let created_msg = match storage_clone
        .publish_message_atomic(&room_id, &chan_id, &mut msg)
        .await
        .unwrap()
    {
        PublishOutcome::Created(m) => m,
        PublishOutcome::Existing(_) => panic!("expected newly created message"),
    };
    assert_eq!(recv_channel(&mut rx).await, chan_id);
    let events_after_msg = storage
        .list_room_events_after(&room_id, &chan_id, 0, 20)
        .await
        .unwrap();
    assert_eq!(events_after_msg.len(), 2);
    assert_eq!(events_after_msg[0].kind, "message");
    assert_eq!(events_after_msg[1].kind, "delivery");
    let mut cursor = events_after_msg.last().unwrap().event_id;

    // Duplicate publication replay does NOT emit a new event or spurious notification.
    let mut dup_msg = msg.clone();
    dup_msg.id = new_tsid();
    assert!(matches!(
        storage_clone
            .publish_message_atomic(&room_id, &chan_id, &mut dup_msg)
            .await
            .unwrap(),
        PublishOutcome::Existing(_)
    ));
    assert!(matches!(
        rx.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));

    // 2. create_task_atomic & update_task_atomic notify post-commit.
    let mut task = Task {
        id: new_tsid(),
        room_id: room_id.clone(),
        channel_id: chan_id.clone(),
        seq: 0,
        parent_task_id: None,
        depends_on_task_ids: vec![],
        title: "Broadcast task".into(),
        description: None,
        status: TaskStatus::Todo,
        assignee_member_id: Some(agent_id.clone()),
        created_by_member_id: Some(human_id.clone()),
        note: None,
        source_message_seq: None,
        created_at: now,
        updated_at: now,
        started_at: None,
        finished_at: None,
    };
    let created_task = storage_clone.create_task_atomic(&mut task).await.unwrap();
    assert_eq!(recv_channel(&mut rx).await, chan_id);
    let events_after_task = storage
        .list_room_events_after(&room_id, &chan_id, cursor, 20)
        .await
        .unwrap();
    assert_eq!(events_after_task.len(), 1);
    assert_eq!(events_after_task[0].kind, "task");
    cursor = events_after_task[0].event_id;

    // Failed/rolled-back write (nonexistent task) emits NO notification.
    let noop_patch = conflua_storage::repo::tasks::TaskPatch::default();
    assert!(storage_clone
        .update_task_atomic(
            &room_id,
            &chan_id,
            "missing-task-id",
            &noop_patch,
            Utc::now()
        )
        .await
        .is_err());
    assert!(matches!(
        rx.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));

    let in_progress_patch = conflua_storage::repo::tasks::TaskPatch {
        status: Some(TaskStatus::InProgress),
        ..Default::default()
    };
    storage_clone
        .update_task_atomic(
            &room_id,
            &chan_id,
            &created_task.id,
            &in_progress_patch,
            Utc::now(),
        )
        .await
        .unwrap();
    assert_eq!(recv_channel(&mut rx).await, chan_id);
    let events_after_update = storage
        .list_room_events_after(&room_id, &chan_id, cursor, 20)
        .await
        .unwrap();
    assert_eq!(events_after_update.len(), 1);
    cursor = events_after_update[0].event_id;

    // 3. complete_delivery_atomic notifies post-commit.
    let mut done_deliv = created_msg.deliveries[0].clone();
    done_deliv.status = DeliveryStatus::Received;
    done_deliv.received_at = Some(Utc::now());
    done_deliv.updated_at = Utc::now();
    storage_clone
        .complete_delivery_atomic(&room_id, &chan_id, &created_msg.id, &done_deliv)
        .await
        .unwrap();
    assert_eq!(recv_channel(&mut rx).await, chan_id);
    let events_after_delivery = storage
        .list_room_events_after(&room_id, &chan_id, cursor, 20)
        .await
        .unwrap();
    assert_eq!(events_after_delivery.len(), 1);
    assert_eq!(events_after_delivery[0].kind, "delivery");
    cursor = events_after_delivery[0].event_id;

    // 4. Member group insert/update & clear_channel_atomic notify post-commit.
    let group = MemberGroup {
        id: new_tsid(),
        room_id: room_id.clone(),
        channel_id: chan_id.clone(),
        name: "Core".into(),
        parent_group_id: None,
        deleted_at: None,
    };
    storage_clone.insert_member_group(&group).await.unwrap();
    assert_eq!(recv_channel(&mut rx).await, chan_id);
    let events_after_group = storage
        .list_room_events_after(&room_id, &chan_id, cursor, 20)
        .await
        .unwrap();
    assert_eq!(events_after_group.len(), 1);
    assert_eq!(events_after_group[0].kind, "room");
    cursor = events_after_group[0].event_id;

    storage_clone
        .clear_channel_atomic(&room_id, &chan_id, Utc::now(), &[])
        .await
        .unwrap();
    assert_eq!(recv_channel(&mut rx).await, chan_id);
    let events_after_clear = storage
        .list_room_events_after(&room_id, &chan_id, cursor, 20)
        .await
        .unwrap();
    assert_eq!(events_after_clear.len(), 1);
    assert_eq!(events_after_clear[0].kind, "clear");

    storage.pool().close().await;
}

#[tokio::test]
async fn batch_message_hydration_message_exists_and_heads_index_plan() {
    use conflua_domain::models::{
        CapabilityReference, DeliveryMode, MemberGroup, MessageGroupMention,
    };

    let (_dir, storage) = setup_storage().await;
    let (room_id, chan_id, human_id, agent_id, session_id) = setup_channel_fixture(&storage).await;
    let now = Utc::now();

    // Add a second agent + group so messages carry multiple mentions, group_mentions, recipients,
    // capabilities, and deliveries in deterministic order.
    let agent2_id = new_tsid();
    let session2_id = new_tsid();
    storage
        .upsert_session(
            &room_id,
            &Session {
                id: session2_id.clone(),
                name: "Worker2".into(),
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
            &chan_id,
            &Member {
                id: agent2_id.clone(),
                kind: MemberKind::Agent,
                session_id: Some(session2_id.clone()),
                group_id: None,
                name: "Worker2".into(),
                initials: "W2".into(),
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
    let group = MemberGroup {
        id: new_tsid(),
        room_id: room_id.clone(),
        channel_id: chan_id.clone(),
        name: "Backend".into(),
        parent_group_id: None,
        deleted_at: None,
    };
    storage.insert_member_group(&group).await.unwrap();

    // Insert 55 messages (exceeds typical 50-message page) with rich relations.
    let mut created_ids = Vec::with_capacity(55);
    for idx in 1..=55usize {
        let sender = if idx % 2 == 1 { &human_id } else { &agent_id };
        let sender_name = if idx % 2 == 1 { "用户" } else { "Worker" };
        let d1 = Delivery {
            id: format!("del-{idx}-a"),
            target_member_id: agent_id.clone(),
            target_session_id: session_id.clone(),
            client_message_id: format!("cm-{idx}-a"),
            status: if idx % 3 == 0 {
                DeliveryStatus::Queued
            } else {
                DeliveryStatus::Pending
            },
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
            delivery_mode: if idx % 3 == 0 {
                DeliveryMode::Pull
            } else {
                DeliveryMode::Push
            },
        };
        let d2 = Delivery {
            id: format!("del-{idx}-b"),
            target_member_id: agent2_id.clone(),
            target_session_id: session2_id.clone(),
            client_message_id: format!("cm-{idx}-b"),
            status: DeliveryStatus::Received,
            updated_at: now,
            deleted_at: Some(now),
            queued_at: None,
            received_at: Some(now),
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
        };
        let mut msg = Message {
            id: format!("msg-batch-{idx:03}"),
            publication_id: Some(format!("pub-batch-{idx:03}")),
            seq: 0,
            sender_id: sender.clone(),
            sender_name: sender_name.into(),
            sender_channel_id: None,
            sender_channel_name: None,
            content: format!("batch message #{idx}"),
            capabilities: vec![CapabilityReference::Skill {
                id: format!("skill-{idx}"),
                name: format!("Skill {idx}"),
            }],
            mentioned_member_ids: vec![agent2_id.clone(), agent_id.clone()],
            mentioned_group_ids: vec![group.id.clone()],
            group_mentions: vec![MessageGroupMention {
                group_id: group.id.clone(),
                name: group.name.clone(),
            }],
            recipient_ids: vec![agent_id.clone(), agent2_id.clone()],
            reply_to_message_id: created_ids.last().cloned(),
            created_at: now,
            deliveries: vec![d1, d2],
            message_kind: conflua_domain::models::MessageKind::Chat,
            direct_meta: None,
        };
        let saved = match storage
            .publish_message_atomic(&room_id, &chan_id, &mut msg)
            .await
            .unwrap()
        {
            PublishOutcome::Created(m) => m,
            PublishOutcome::Existing(_) => panic!("expected Created"),
        };
        created_ids.push(saved.id);
    }

    // 1. Batch hydration via select_message_window_page preserves exact order and child arrays.
    let page = storage
        .select_message_window_page(
            &room_id,
            &chan_id,
            &conflua_storage::MessageFilter {
                limit: 50,
                ..Default::default()
            },
            false,
        )
        .await
        .unwrap();
    assert_eq!(page.messages.len(), 50);
    assert!(page.has_more);
    assert!(!page.has_newer);
    assert_eq!(page.messages[0].seq, 6);
    assert_eq!(page.messages[49].seq, 55);
    for msg in &page.messages {
        let idx = msg.seq as usize;
        assert_eq!(
            msg.sender_name,
            if idx % 2 == 1 { "用户" } else { "Worker" }
        );
        assert_eq!(
            msg.mentioned_member_ids,
            vec![agent2_id.clone(), agent_id.clone()]
        );
        assert_eq!(msg.mentioned_group_ids, vec![group.id.clone()]);
        assert_eq!(msg.group_mentions.len(), 1);
        assert_eq!(msg.group_mentions[0].name, "Backend");
        assert_eq!(msg.recipient_ids, vec![agent_id.clone(), agent2_id.clone()]);
        assert_eq!(msg.deliveries.len(), 2);
        assert_eq!(msg.deliveries[0].id, format!("del-{idx}-a"));
        assert_eq!(msg.deliveries[1].id, format!("del-{idx}-b"));
    }

    // 2. select_around_message_window & list_message_updates & list_member_inbox batch hydration.
    let around = storage
        .select_around_message_window(
            &room_id,
            &chan_id,
            25,
            &conflua_storage::MessageFilter {
                limit: 10,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(around.messages.len(), 10);
    let around_seqs: Vec<i64> = around.messages.iter().map(|m| m.seq).collect();
    assert_eq!(around_seqs, (21..=30).collect::<Vec<_>>());
    assert!(around.messages.iter().all(|m| m.deliveries.len() == 2));

    let updates = storage
        .list_message_updates(
            &room_id,
            &chan_id,
            &[created_ids[0].clone(), created_ids[54].clone()],
            &[],
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(updates.len(), 2);
    assert_eq!(updates[0].seq, 1);
    assert_eq!(updates[1].seq, 55);
    assert_eq!(updates[1].deliveries.len(), 2);

    let inbox = storage
        .list_member_inbox(&room_id, &chan_id, &agent_id, 50, false)
        .await
        .unwrap();
    assert_eq!(inbox.items.len(), 18); // multiples of 3 in 1..=55
    assert_eq!(inbox.items[0].message.seq, 3);
    assert_eq!(inbox.items[0].message.deliveries.len(), 2);

    // 3. Lightweight message_exists_in_channel check (active, soft-deleted, wrong channel, missing).
    assert!(storage
        .message_exists_in_channel(&room_id, &chan_id, &created_ids[0])
        .await
        .unwrap());
    assert!(!storage
        .message_exists_in_channel(&room_id, "other-channel", &created_ids[0])
        .await
        .unwrap());
    assert!(!storage
        .message_exists_in_channel(&room_id, &chan_id, "nonexistent-msg")
        .await
        .unwrap());
    storage
        .mark_message_deleted(&room_id, &chan_id, &created_ids[0], now)
        .await
        .unwrap();
    assert!(!storage
        .message_exists_in_channel(&room_id, &chan_id, &created_ids[0])
        .await
        .unwrap());

    // 4. list_channel_message_heads_summary skips trailing human msg (#55) -> returns latest agent msg (#54),
    //    and EXPLAIN QUERY PLAN confirms SQLite uses `messages_active_channel_seq` partial index.
    let (heads, has_active_agents) = storage.list_channel_message_heads_summary().await.unwrap();
    assert_eq!(heads, vec![(room_id.clone(), chan_id.clone(), 54)]);
    assert!(has_active_agents);

    if let DbPool::Sqlite(pool) = storage.pool() {
        let plan_rows: Vec<(i64, i64, i64, String)> = sqlx::query_as(
            "EXPLAIN QUERY PLAN
             SELECT c.room_id AS room_id,
                    c.id AS channel_id,
                    COALESCE((
                        SELECT m.seq
                        FROM messages m
                        WHERE m.room_id = c.room_id
                          AND m.channel_id = c.id
                          AND m.is_deleted = 0
                          AND NOT EXISTS (
                              SELECT 1
                              FROM members hm
                              WHERE hm.room_id = c.room_id
                                AND hm.channel_id = c.id
                                AND hm.kind = 'human'
                                AND hm.is_deleted = 0
                                AND hm.id = m.publisher_id
                          )
                        ORDER BY m.seq DESC
                        LIMIT 1
                    ), 0) AS latest_seq
             FROM channels c
             INNER JOIN rooms r ON r.id = c.room_id AND r.is_deleted = 0
             WHERE c.is_deleted = 0 AND c.status = 'active'
             ORDER BY c.room_id ASC, c.is_default DESC, c.created_at ASC, c.id ASC",
        )
        .fetch_all(pool)
        .await
        .unwrap();
        let plan_text: String = plan_rows
            .iter()
            .map(|r| r.3.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            plan_text.contains("messages_active_channel_seq"),
            "expected correlated subquery to use partial index messages_active_channel_seq, got:\n{plan_text}"
        );
    }

    storage.pool().close().await;
}

#[tokio::test]
async fn sqlite_file_rw_pool_split_prevents_write_starvation_of_concurrent_reads() {
    use std::time::Duration as StdDuration;

    let (_dir, storage) = setup_storage().await;
    assert!(
        storage.has_split_sqlite_read_pool(),
        "file-backed SQLite Storage::new must automatically split a concurrent read-only pool"
    );
    assert_eq!(
        storage
            .sqlite_read_pool()
            .expect("split read pool")
            .options()
            .get_max_connections(),
        conflua_storage::DEFAULT_SQLITE_READ_MAX_CONNECTIONS
    );

    let (room_id, chan_id, human_id, agent_id, session_id) = setup_channel_fixture(&storage).await;
    let now = Utc::now();
    let mut task = Task {
        id: new_tsid(),
        room_id: room_id.clone(),
        channel_id: chan_id.clone(),
        seq: 0,
        parent_task_id: None,
        depends_on_task_ids: vec![],
        title: "Committed before write lock".into(),
        description: None,
        status: TaskStatus::Todo,
        assignee_member_id: Some(agent_id.clone()),
        created_by_member_id: Some(human_id.clone()),
        note: None,
        source_message_seq: None,
        created_at: now,
        updated_at: now,
        started_at: None,
        finished_at: None,
    };
    let created_task = storage.create_task_atomic(&mut task).await.unwrap();

    // Hold the sole write connection open inside an active BEGIN IMMEDIATE transaction.
    let write_pool = match storage.pool() {
        DbPool::Sqlite(p) => p,
        DbPool::Postgres(_) => unreachable!(),
    };
    assert_eq!(write_pool.options().get_max_connections(), 1);
    let mut write_tx = conflua_storage::begin_sqlite_write(write_pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, is_deleted)
         VALUES ('r_uncommitted', '/tmp/uncommitted', '/tmp/uncommitted', 'Uncommitted', '', 0)",
    )
    .execute(&mut *write_tx)
    .await
    .unwrap();

    // While the write pool is 100% occupied by write_tx, 8 concurrent reads MUST complete
    // promptly via the isolated read-only pool without blocking or seeing uncommitted state.
    let upper_session_id = session_id.to_uppercase();
    let task_filter = conflua_storage::TaskFilter::default();
    let msg_filter = conflua_storage::MessageFilter {
        limit: 20,
        ..Default::default()
    };
    let read_fut = async {
        let (r1, r2, r3, r4, r5, r6, r7, r8) = tokio::join!(
            storage.list_rooms(),
            storage.list_channels(&room_id, Some("active")),
            storage.find_member_by_session_id(&room_id, &chan_id, &upper_session_id),
            storage.list_room_active_agent_channel_bindings(&room_id),
            storage.get_task(&room_id, &chan_id, &created_task.id),
            storage.get_task_by_seq(&room_id, &chan_id, created_task.seq),
            storage.list_tasks_filtered(&room_id, &chan_id, &task_filter),
            storage.select_message_window(&room_id, &chan_id, &msg_filter),
        );
        let rooms = r1.unwrap();
        assert_eq!(rooms.len(), 1, "uncommitted write must not be visible yet");
        assert_eq!(r2.unwrap().len(), 1);
        assert_eq!(r3.unwrap().unwrap().id, agent_id);
        assert_eq!(r4.unwrap().len(), 1);
        assert_eq!(r5.unwrap().unwrap().id, created_task.id);
        assert_eq!(r6.unwrap().unwrap().id, created_task.id);
        assert_eq!(r7.unwrap().len(), 1);
        assert!(r8.unwrap().is_empty());
    };
    tokio::time::timeout(StdDuration::from_millis(500), read_fut)
        .await
        .expect("concurrent reads must not starve while write pool holds an active transaction");

    // Once committed, the read-only pool immediately observes the new row in WAL mode.
    write_tx.commit().await.unwrap();
    let rooms_after = storage.list_rooms().await.unwrap();
    assert_eq!(rooms_after.len(), 2);

    storage.close().await;
}

#[tokio::test]
async fn sqlite_in_memory_storage_shares_single_pool_safely() {
    let pool = open_sqlite_pool(None, 5000, 8).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    assert!(
        !storage.has_split_sqlite_read_pool(),
        "in-memory SQLite must share its single pool so reads see migrated tables"
    );
    assert!(storage.sqlite_read_pool().is_none());

    let (room_id, chan_id, human_id, agent_id, session_id) = setup_channel_fixture(&storage).await;
    assert_eq!(storage.list_rooms().await.unwrap().len(), 1);
    let page = storage
        .list_channels_filtered(&room_id, &conflua_storage::ChannelListFilter::default())
        .await
        .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.channels[0].id, chan_id);

    let member = storage
        .find_member_by_session_id(&room_id, &chan_id, &session_id)
        .await
        .unwrap()
        .expect("in-memory point lookup must find member");
    assert_eq!(member.id, agent_id);
    assert_eq!(
        storage
            .list_room_active_agent_channel_bindings(&room_id)
            .await
            .unwrap()
            .len(),
        1
    );

    let now = Utc::now();
    let mut task = Task {
        id: new_tsid(),
        room_id: room_id.clone(),
        channel_id: chan_id.clone(),
        seq: 0,
        parent_task_id: None,
        depends_on_task_ids: vec![],
        title: "In-memory task".into(),
        description: None,
        status: TaskStatus::InProgress,
        assignee_member_id: Some(agent_id),
        created_by_member_id: Some(human_id),
        note: None,
        source_message_seq: None,
        created_at: now,
        updated_at: now,
        started_at: Some(now),
        finished_at: None,
    };
    let saved = storage.create_task_atomic(&mut task).await.unwrap();
    assert_eq!(
        storage
            .get_task(&room_id, &chan_id, &saved.id)
            .await
            .unwrap()
            .unwrap()
            .title,
        "In-memory task"
    );
    assert_eq!(
        storage
            .get_task_by_seq(&room_id, &chan_id, saved.seq)
            .await
            .unwrap()
            .unwrap()
            .id,
        saved.id
    );

    storage.close().await;
}

#[tokio::test]
async fn task_point_lookups_sql_filtered_tasks_member_bindings_and_channel_pushdown() {
    let (_dir, storage) = setup_storage().await;
    let base = Utc::now();
    let room_id = "r_pushdown".to_string();
    storage
        .insert_room(&Room {
            id: room_id.clone(),
            name: "Pushdown Room".into(),
            workspace_path: "/tmp/ws-pushdown".into(),
            raw_workspace_path: "/tmp/ws-pushdown".into(),
            description: String::new(),
            created_at: Some(base),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();

    // Channels: active default (created later to test is_default DESC), active Beta, active Alpha_100%,
    // archived Legacy, soft-deleted Deleted.
    let ch_def = "ch_def".to_string();
    let ch_beta = "ch_beta".to_string();
    let ch_alpha = "ch_alpha".to_string();
    let ch_arch = "ch_arch".to_string();
    let ch_del = "ch_del".to_string();
    for ch in [
        Channel {
            id: ch_beta.clone(),
            room_id: room_id.clone(),
            name: "Backend Beta".into(),
            description: String::new(),
            working_path: "/tmp/ws-pushdown".into(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Worktree,
            branch: Some("feat/beta".into()),
            base_branch: None,
            base_commit: None,
            created_at: Some(base + Duration::seconds(1)),
            archived_at: None,
        },
        Channel {
            id: ch_alpha.clone(),
            room_id: room_id.clone(),
            name: "Backend_100% Alpha".into(),
            description: String::new(),
            working_path: "/tmp/ws-pushdown".into(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base + Duration::seconds(2)),
            archived_at: None,
        },
        Channel {
            id: ch_def.clone(),
            room_id: room_id.clone(),
            name: "Main Default".into(),
            description: String::new(),
            working_path: "/tmp/ws-pushdown".into(),
            is_default: true,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base + Duration::seconds(10)),
            archived_at: None,
        },
        Channel {
            id: ch_arch.clone(),
            room_id: room_id.clone(),
            name: "Backend Archived".into(),
            description: String::new(),
            working_path: "/tmp/ws-pushdown".into(),
            is_default: false,
            status: ChannelStatus::Archived,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base + Duration::seconds(3)),
            archived_at: Some(base + Duration::seconds(20)),
        },
        Channel {
            id: ch_del.clone(),
            room_id: room_id.clone(),
            name: "Backend Deleted".into(),
            description: String::new(),
            working_path: "/tmp/ws-pushdown".into(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(base + Duration::seconds(4)),
            archived_at: None,
        },
    ] {
        storage.insert_channel(&ch).await.unwrap();
    }
    storage
        .delete_channel(&room_id, &ch_del, base + Duration::seconds(5))
        .await
        .unwrap();

    // --- 1. list_channels_filtered SQL pushdown (status, keyword with LIKE escape, limit/offset) ---
    let kw_active = storage
        .list_channels_filtered(
            &room_id,
            &conflua_storage::ChannelListFilter {
                status: Some("active"),
                keyword: Some("backend"),
                limit: None,
                offset: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(kw_active.total, 2);
    assert_eq!(
        kw_active
            .channels
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ch_beta", "ch_alpha"]
    );

    // Literal `_` and `%` in keyword must be escaped (only matches "Backend_100% Alpha", not "Backend Beta")
    let kw_escaped = storage
        .list_channels_filtered(
            &room_id,
            &conflua_storage::ChannelListFilter {
                status: Some("all"),
                keyword: Some("backend_100%"),
                limit: None,
                offset: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(kw_escaped.total, 1);
    assert_eq!(kw_escaped.channels[0].id, "ch_alpha");

    // Pagination preserves exact total and ordering across all statuses
    let paged = storage
        .list_channels_filtered(
            &room_id,
            &conflua_storage::ChannelListFilter {
                status: Some("all"),
                keyword: None,
                limit: Some(2),
                offset: Some(1),
            },
        )
        .await
        .unwrap();
    assert_eq!(paged.total, 4);
    assert_eq!(
        paged
            .channels
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ch_beta", "ch_alpha"]
    );
    let past_end = storage
        .list_channels_filtered(
            &room_id,
            &conflua_storage::ChannelListFilter {
                status: Some("all"),
                keyword: None,
                limit: Some(10),
                offset: Some(99),
            },
        )
        .await
        .unwrap();
    assert_eq!(past_end.total, 4);
    assert!(past_end.channels.is_empty());

    // --- 2. find_member_by_session_id & list_room_active_agent_channel_bindings ---
    for sid in ["Sess-Shared", "Sess-Only-Beta", "Sess-Archived"] {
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
                    observed_at: Some(base),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
    }
    let mk_member = |id: &str, kind: MemberKind, sid: Option<&str>| Member {
        id: id.into(),
        kind,
        session_id: sid.map(str::to_string),
        group_id: None,
        name: id.into(),
        initials: "M".into(),
        presence: Presence::Available,
        activity: String::new(),
        activity_source: "codex".into(),
        observed_at: Some(base),
        deleted_at: None,
        hosting_mode: conflua_domain::models::HostingMode::Managed,
        last_external_seen_at: None,
    };
    storage
        .insert_member(
            &room_id,
            &ch_def,
            &mk_member("m_human", MemberKind::Human, None),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_def,
            &mk_member("m_shared_def", MemberKind::Agent, Some("Sess-Shared")),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_def,
            &mk_member("m_unbound", MemberKind::Agent, None),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_beta,
            &mk_member("m_shared_beta", MemberKind::Agent, Some("Sess-Shared")),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_beta,
            &mk_member("m_only_beta", MemberKind::Agent, Some("Sess-Only-Beta")),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            &room_id,
            &ch_arch,
            &mk_member("m_arch_agent", MemberKind::Agent, Some("Sess-Archived")),
        )
        .await
        .unwrap();

    // Case-insensitive point lookup
    let found = storage
        .find_member_by_session_id(&room_id, &ch_def, "sess-shared")
        .await
        .unwrap()
        .expect("should find member by session_id case-insensitively");
    assert_eq!(found.id, "m_shared_def");
    assert!(storage
        .find_member_by_session_id(&room_id, &ch_def, "   ")
        .await
        .unwrap()
        .is_none());
    assert!(storage
        .find_member_by_session_id(&room_id, &ch_alpha, "Sess-Shared")
        .await
        .unwrap()
        .is_none());

    // Single-SQL cross-channel bindings match reference multi-query calculation exactly
    let bindings = storage
        .list_room_active_agent_channel_bindings(&room_id)
        .await
        .unwrap();
    let expected = vec![
        conflua_storage::RoomAgentChannelBinding {
            session_id: "Sess-Shared".into(),
            channel_id: ch_def.clone(),
            channel_name: "Main Default".into(),
            is_default: true,
            workspace_kind: WorkspaceKind::Existing,
        },
        conflua_storage::RoomAgentChannelBinding {
            session_id: "Sess-Only-Beta".into(),
            channel_id: ch_beta.clone(),
            channel_name: "Backend Beta".into(),
            is_default: false,
            workspace_kind: WorkspaceKind::Worktree,
        },
        conflua_storage::RoomAgentChannelBinding {
            session_id: "Sess-Shared".into(),
            channel_id: ch_beta.clone(),
            channel_name: "Backend Beta".into(),
            is_default: false,
            workspace_kind: WorkspaceKind::Worktree,
        },
    ];
    assert_eq!(bindings, expected);

    // --- 3. get_task, get_task_by_seq, and list_tasks_filtered SQL pushdown ---
    let mk_task = |id: &str,
                   title: &str,
                   status: TaskStatus,
                   parent: Option<&str>,
                   deps: Vec<&str>,
                   assignee: Option<&str>| Task {
        id: id.into(),
        room_id: room_id.clone(),
        channel_id: ch_def.clone(),
        seq: 0,
        parent_task_id: parent.map(str::to_string),
        depends_on_task_ids: deps.into_iter().map(str::to_string).collect(),
        title: title.into(),
        description: None,
        status,
        assignee_member_id: assignee.map(str::to_string),
        created_by_member_id: Some("m_human".into()),
        note: None,
        source_message_seq: None,
        created_at: base,
        updated_at: base,
        started_at: None,
        finished_at: None,
    };
    let t1 = storage
        .create_task_atomic(&mut mk_task(
            "t1",
            "Root Todo",
            TaskStatus::Todo,
            None,
            vec![],
            Some("m_shared_def"),
        ))
        .await
        .unwrap();
    let t2 = storage
        .create_task_atomic(&mut mk_task(
            "t2",
            "Done Dep",
            TaskStatus::Done,
            Some("t1"),
            vec!["t1"],
            Some("m_unbound"),
        ))
        .await
        .unwrap();
    let t3 = storage
        .create_task_atomic(&mut mk_task(
            "t3",
            "InProgress Child",
            TaskStatus::InProgress,
            Some("t1"),
            vec!["t2", "t1"],
            Some("m_shared_def"),
        ))
        .await
        .unwrap();
    let _t4 = storage
        .create_task_atomic(&mut mk_task(
            "t4",
            "Cancelled",
            TaskStatus::Cancelled,
            None,
            vec![],
            Some("m_shared_def"),
        ))
        .await
        .unwrap();
    let t5_del = storage
        .create_task_atomic(&mut mk_task(
            "t5_del",
            "ToDelete",
            TaskStatus::Todo,
            None,
            vec![],
            None,
        ))
        .await
        .unwrap();
    storage
        .delete_task(&room_id, &ch_def, &t5_del.id, base)
        .await
        .unwrap();

    // Point lookups preserve exact dependency ordering and ignore soft-deleted tasks
    let got_t3 = storage
        .get_task(&room_id, &ch_def, &t3.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got_t3.depends_on_task_ids, vec!["t2", "t1"]);
    let got_t3_seq = storage
        .get_task_by_seq(&room_id, &ch_def, t3.seq)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got_t3_seq, got_t3);
    assert!(storage
        .get_task(&room_id, &ch_def, &t5_del.id)
        .await
        .unwrap()
        .is_none());
    assert!(storage
        .get_task_by_seq(&room_id, &ch_def, t5_del.seq)
        .await
        .unwrap()
        .is_none());

    // Filtered queries push predicates into SQL and hydrate matching task dependencies only
    let open_only = storage
        .list_tasks_filtered(
            &room_id,
            &ch_def,
            &conflua_storage::TaskFilter {
                include_closed: false,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        open_only.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        vec![t1.id.as_str(), t3.id.as_str()]
    );
    assert_eq!(open_only[1].depends_on_task_ids, vec!["t2", "t1"]);

    let children_of_t1 = storage
        .list_tasks_filtered(
            &room_id,
            &ch_def,
            &conflua_storage::TaskFilter {
                parent_task_id: Some("t1".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        children_of_t1
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        vec![t2.id.as_str(), t3.id.as_str()]
    );

    let assigned_in_progress = storage
        .list_tasks_filtered(
            &room_id,
            &ch_def,
            &conflua_storage::TaskFilter {
                status: Some(TaskStatus::InProgress),
                assignee_member_id: Some("m_shared_def".into()),
                include_closed: false,
                parent_task_id: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(assigned_in_progress.len(), 1);
    assert_eq!(assigned_in_progress[0].id, t3.id);

    // Contradictory filter (include_closed=false + status=Done) short-circuits cleanly to empty
    let impossible = storage
        .list_tasks_filtered(
            &room_id,
            &ch_def,
            &conflua_storage::TaskFilter {
                status: Some(TaskStatus::Done),
                include_closed: false,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(impossible.is_empty());

    storage.close().await;
}
