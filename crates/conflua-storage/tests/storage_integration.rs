use chrono::{Duration, Utc};
use conflua_domain::models::{
    CapabilityReference, Channel, ChannelStatus, Delivery, DeliveryStatus, Member,
    MemberContextQuery, MemberGroup, MemberKind, Message, MessageGroupMention, Presence, Room,
    Session, SubmissionMethod, Task, TaskStatus, WorkspaceKind,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::{
    migrate_sqlite, open_sqlite_pool, DbPool, MessageFilter, Storage,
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
        }],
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
        content: "Normal followup message".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![agent_id.clone()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![agent_id.clone()],
        reply_to_message_id: Some(m1_id.clone()),
        created_at: now,
        deliveries: vec![],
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
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].kind, "message");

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
