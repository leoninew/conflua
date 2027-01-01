use super::*;
use crate::pool::DbPool;
use crate::repo::{MessageFilter, MessageSearchFilter, Storage};
use crate::{migrate_sqlite, open_sqlite_pool};
use conflua_domain::models::{
    Channel, ChannelStatus, DeliveryStatus, Member, MemberKind, MessageGroupMention, Presence,
    Room, Session, SubmissionMethod, WorkspaceKind,
};
use tempfile::tempdir;

#[tokio::test]
async fn cancel_unfinished_deliveries_for_channel_scopes_by_member_and_records_events() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("queue_clear.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: "/tmp/ws".into(),
            raw_workspace_path: "/tmp/ws".into(),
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
            working_path: "/tmp/ws".into(),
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

    for (sid, mid, name) in [("s1", "a1", "Alpha"), ("s2", "a2", "Beta")] {
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: sid.into(),
                    name: name.into(),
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
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some(sid.into()),
                    group_id: None,
                    name: name.into(),
                    initials: "AB".into(),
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

    let make_delivery = |id: &str, mid: &str, sid: &str, status: DeliveryStatus| Delivery {
        id: id.into(),
        target_member_id: mid.into(),
        target_session_id: sid.into(),
        client_message_id: format!("cid-{id}"),
        status,
        updated_at: now,
        deleted_at: None,
        queued_at: (status == DeliveryStatus::Queued).then_some(now),
        received_at: (status == DeliveryStatus::Received).then_some(now),
        received_item_id: (status == DeliveryStatus::Received).then(|| "item-1".into()),
        received_turn_id: (status == DeliveryStatus::Received).then(|| "turn-1".into()),
        activation_attempted_at: None,
        note: None,
        queued_submission_id: (status == DeliveryStatus::Queued).then(|| format!("sub-{id}")),
        receipt: None,
        error: None,
        submission_method: (status == DeliveryStatus::Queued).then_some(SubmissionMethod::Queue),
        steered_turn_id: None,
        delivery_mode: conflua_domain::models::DeliveryMode::Push,
    };

    // Message 1: u1 -> a1 (queued) and a2 (pending)
    let m1 = Message {
        id: "m1".into(),
        publication_id: Some("p1".into()),
        seq: 1,
        sender_id: "u1".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "msg 1".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into(), "a2".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into(), "a2".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![
            make_delivery("d1", "a1", "s1", DeliveryStatus::Queued),
            make_delivery("d2", "a2", "s2", DeliveryStatus::Pending),
        ],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    // Message 2: a2 -> a1 (pending) + already received delivery shouldn't be deleted
    let m2 = Message {
        id: "m2".into(),
        publication_id: Some("p2".into()),
        seq: 2,
        sender_id: "a2".into(),
        sender_name: "Beta".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "msg 2".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![make_delivery("d3", "a1", "s1", DeliveryStatus::Pending)],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    // Message 3: u1 -> a2 (received only)
    let m3 = Message {
        id: "m3".into(),
        publication_id: Some("p3".into()),
        seq: 3,
        sender_id: "u1".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "msg 3".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a2".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a2".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![make_delivery("d4", "a2", "s2", DeliveryStatus::Received)],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage.insert_message("r1", "c1", &m1).await.unwrap();
    storage.insert_message("r1", "c1", &m2).await.unwrap();
    storage.insert_message("r1", "c1", &m3).await.unwrap();

    // Clear scoped to u1: matches m1 (sender=u1, 2 deliveries -> 1 distinct message)
    // and leaves m2 (a2->a1) active and m3 (received) untouched!
    let out_u1 = storage
        .cancel_unfinished_deliveries_for_channel("r1", "c1", Some("u1"), now)
        .await
        .unwrap();
    assert_eq!(out_u1.removed_messages, 1);
    assert_eq!(out_u1.cleared_deliveries, 2);
    assert_eq!(
        out_u1.codex_targets,
        vec![("s1".into(), Some("sub-d1".into()))]
    );
    assert_eq!(
        storage.count_active_deliveries("r1", "c1").await.unwrap(),
        1
    );

    // Clear remaining channel queue without member filter -> clears m2's pending delivery
    let out_all = storage
        .cancel_unfinished_deliveries_for_channel("r1", "c1", None, now)
        .await
        .unwrap();
    assert_eq!(out_all.removed_messages, 1);
    assert_eq!(out_all.cleared_deliveries, 1);
    assert_eq!(
        storage.count_active_deliveries("r1", "c1").await.unwrap(),
        0
    );
    // Received delivery on m3 remains intact
    let loaded_m3 = storage
        .find_message("r1", "c1", "m3")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded_m3.deliveries[0].status, DeliveryStatus::Received);
    assert!(loaded_m3.deliveries[0].deleted_at.is_none());
    // Delivery events were appended
    let events = storage
        .list_room_events_after("r1", "c1", 0, 50)
        .await
        .unwrap();
    assert_eq!(events.iter().filter(|e| e.kind == "delivery").count(), 3);
}

#[tokio::test]
async fn interrupt_submitting_deliveries_transitions_to_unknown_and_records_events() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("recover-submitting.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "R".into(),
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
    for (mid, sid) in [("a1", "s1"), ("a2", "s2")] {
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
                    initials: mid.into(),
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
    }

    let mk_delivery = |id: &str, mid: &str, sid: &str, st: DeliveryStatus| Delivery {
        id: id.into(),
        target_member_id: mid.into(),
        target_session_id: sid.into(),
        client_message_id: format!("cm-{id}"),
        status: st,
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
    };
    let m1 = Message {
        id: "m1".into(),
        publication_id: Some("p1".into()),
        seq: 1,
        sender_id: "u1".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "msg 1".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into(), "a2".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into(), "a2".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![
            mk_delivery("d-sub", "a1", "s1", DeliveryStatus::Submitting),
            mk_delivery("d-pend", "a2", "s2", DeliveryStatus::Pending),
        ],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage.insert_message("r1", "c1", &m1).await.unwrap();

    let recovered = storage
        .interrupt_submitting_deliveries(Utc::now())
        .await
        .unwrap();
    assert_eq!(
        recovered,
        vec![("r1".into(), "c1".into(), "d-sub".into(), "m1".into())]
    );

    let loaded = storage
        .find_message("r1", "c1", "m1")
        .await
        .unwrap()
        .unwrap();
    let d_sub = loaded.deliveries.iter().find(|d| d.id == "d-sub").unwrap();
    let d_pend = loaded.deliveries.iter().find(|d| d.id == "d-pend").unwrap();
    assert_eq!(d_sub.status, DeliveryStatus::Unknown);
    assert_eq!(d_sub.error.as_deref(), Some(INTERRUPTED_SUBMISSION_ERROR));
    assert_eq!(d_pend.status, DeliveryStatus::Pending);

    let events = storage
        .list_room_events_after("r1", "c1", 0, 50)
        .await
        .unwrap();
    assert!(events.iter().any(|e| e.kind == "delivery"
        && e.entity_id == "d-sub"
        && e.message_id.as_deref() == Some("m1")));

    // Second call is a no-op
    assert!(storage
        .interrupt_submitting_deliveries(Utc::now())
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn select_around_message_window_centers_on_target_seq_with_exact_flags() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("around-seq.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "R".into(),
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

    for seq in 1..=10 {
        let mut m = Message {
            id: format!("m{seq}"),
            publication_id: Some(format!("p{seq}")),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            sender_channel_id: None,
            sender_channel_name: None,
            content: format!("msg-{seq}"),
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
            .publish_message_atomic("r1", "c1", &mut m)
            .await
            .unwrap();
    }

    // Middle: around_seq=5, limit=5 -> older_quota=3 (3,4,5), newer_quota=2 (6,7)
    let mid = storage
        .select_around_message_window(
            "r1",
            "c1",
            5,
            &MessageFilter {
                limit: 5,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let seqs: Vec<i64> = mid.messages.iter().map(|m| m.seq).collect();
    assert_eq!(seqs, vec![3, 4, 5, 6, 7]);
    assert!(mid.has_more);
    assert!(mid.has_newer);

    // Near start: around_seq=1, limit=4 -> takes [1, 2, 3, 4], has_more=false, has_newer=true
    let start = storage
        .select_around_message_window(
            "r1",
            "c1",
            1,
            &MessageFilter {
                limit: 4,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        start.messages.iter().map(|m| m.seq).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    assert!(!start.has_more);
    assert!(start.has_newer);

    // Near end: around_seq=10, limit=4 -> takes [7, 8, 9, 10], has_more=true, has_newer=false
    let end = storage
        .select_around_message_window(
            "r1",
            "c1",
            10,
            &MessageFilter {
                limit: 4,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        end.messages.iter().map(|m| m.seq).collect::<Vec<_>>(),
        vec![7, 8, 9, 10]
    );
    assert!(end.has_more);
    assert!(!end.has_newer);
}

#[tokio::test]
async fn phase3_search_filter_updates_delete_publication_and_queue_pagination() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("phase3_storage.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let base_ts = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: dir.path().to_string_lossy().to_string(),
            raw_workspace_path: dir.path().to_string_lossy().to_string(),
            description: String::new(),
            created_at: Some(base_ts),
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
            created_at: Some(base_ts),
            archived_at: None,
        })
        .await
        .unwrap();
    storage
        .insert_member_group(&conflua_domain::models::MemberGroup {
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
                name: "s1".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: None,
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(base_ts),
                can_rename: true,
            },
        )
        .await
        .unwrap();
    storage
        .upsert_session(
            "r1",
            &Session {
                id: "s2".into(),
                name: "s2".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: None,
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(base_ts),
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
                activity_source: "ui".into(),
                observed_at: Some(base_ts),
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
                name: "Bot1".into(),
                initials: "B1".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "codex".into(),
                observed_at: Some(base_ts),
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
                id: "a2".into(),
                kind: MemberKind::Agent,
                session_id: Some("s2".into()),
                group_id: None,
                name: "Bot2".into(),
                initials: "B2".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "codex".into(),
                observed_at: Some(base_ts),
                deleted_at: None,
                hosting_mode: conflua_domain::models::HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    let make_delivery =
        |id: &str, member_id: &str, session_id: &str, status: DeliveryStatus| Delivery {
            id: id.into(),
            target_member_id: member_id.into(),
            target_session_id: session_id.into(),
            client_message_id: format!("cm-{id}"),
            status,
            updated_at: base_ts,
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
        };

    let mut m1 = Message {
        id: "m1".into(),
        publication_id: Some("pub-1".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "Alice".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "Hello 100%_check ```rust\nfn main() {}\n```".into(),
        capabilities: vec![CapabilityReference::Skill {
            id: "sk1".into(),
            name: "Skill 1".into(),
        }],
        mentioned_member_ids: vec!["a1".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into()],
        reply_to_message_id: None,
        created_at: base_ts,
        deliveries: vec![make_delivery("d1", "a1", "s1", DeliveryStatus::Pending)],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c1", &mut m1)
        .await
        .unwrap();

    let mut m2 = Message {
        id: "m2".into(),
        publication_id: Some("pub-2".into()),
        seq: 0,
        sender_id: "a1".into(),
        sender_name: "Bot1".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "Reply with ![img](https://example.com/a.png)".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![],
        mentioned_group_ids: vec!["g1".into()],
        group_mentions: vec![MessageGroupMention {
            group_id: "g1".into(),
            name: "Backend".into(),
        }],
        recipient_ids: vec!["a2".into()],
        reply_to_message_id: Some("m1".into()),
        created_at: base_ts + chrono::Duration::seconds(10),
        deliveries: vec![make_delivery("d2", "a2", "s2", DeliveryStatus::Queued)],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c1", &mut m2)
        .await
        .unwrap();

    let mut m3 = Message {
        id: "m3".into(),
        publication_id: Some("pub-3".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "Alice".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "Plain note without code or image".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a2".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a2".into()],
        reply_to_message_id: None,
        created_at: base_ts + chrono::Duration::seconds(20),
        deliveries: vec![make_delivery("d3", "a2", "s2", DeliveryStatus::Received)],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c1", &mut m3)
        .await
        .unwrap();

    // 1. Structured 17-field search: literal %/_ escaping in term, has_code, has_image, has_reply
    let term_page = storage
        .select_message_window_page(
            "r1",
            "c1",
            &MessageFilter {
                search_filter: Some(MessageSearchFilter {
                    terms: vec!["100%_CHECK".into()],
                    has_code: Some(true),
                    has_image: Some(false),
                    has_reply: Some(false),
                    ..Default::default()
                }),
                limit: 20,
                ..Default::default()
            },
            false,
        )
        .await
        .unwrap();
    assert_eq!(term_page.messages.len(), 1);
    assert_eq!(term_page.messages[0].id, "m1");

    // Positive targets OR rule: recipient_id=a1 OR group_name=backend -> matches m1 and m2
    let or_page = storage
        .select_message_window_page(
            "r1",
            "c1",
            &MessageFilter {
                search_filter: Some(MessageSearchFilter {
                    recipient_ids: vec!["a1".into()],
                    group_names: vec!["backend".into()],
                    ..Default::default()
                }),
                limit: 20,
                ..Default::default()
            },
            false,
        )
        .await
        .unwrap();
    assert_eq!(
        or_page
            .messages
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["m1", "m2"]
    );

    // 2. list_message_updates respects retained_ids and seq ASC
    let updates = storage
        .list_message_updates(
            "r1",
            "c1",
            &["m3".into(), "m1".into(), "m2".into()],
            &["m3".into()],
            Some("a1"),
            Some("100%_"),
        )
        .await
        .unwrap();
    assert_eq!(
        updates.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        vec!["m1", "m3"]
    );

    // 3. select_active_queue_page counts only pending/submitting/queued (m1 & m2, not m3)
    let q1 = storage
        .select_active_queue_page("r1", "c1", None, None, 1)
        .await
        .unwrap();
    assert_eq!(q1.total_messages, 2);
    assert!(q1.has_more);
    assert_eq!(q1.messages.len(), 1);
    assert_eq!(q1.messages[0].id, "m2");
    assert_eq!(q1.next_before_seq, Some(2));

    let q2 = storage
        .select_active_queue_page("r1", "c1", None, q1.next_before_seq, 1)
        .await
        .unwrap();
    assert_eq!(q2.total_messages, 2);
    assert!(!q2.has_more);
    assert_eq!(q2.messages.len(), 1);
    assert_eq!(q2.messages[0].id, "m1");
    assert_eq!(q2.next_before_seq, None);

    // 4. Publication replay mismatch -> 409 publication_id_conflict
    let mut conflict = m1.clone();
    conflict.id = "m1-dup".into();
    conflict.content = "different content".into();
    let err = storage
        .publish_message_atomic("r1", "c1", &mut conflict)
        .await
        .unwrap_err();
    assert_eq!(err.code, "publication_id_conflict");

    // 5. delete_message_atomic soft-deletes message + deliveries + appends message_deleted event
    storage
        .delete_message_atomic("r1", "c1", "m1", Utc::now())
        .await
        .unwrap();
    assert!(storage
        .find_message("r1", "c1", "m1")
        .await
        .unwrap()
        .is_none());
    let events = storage
        .list_room_events_after("r1", "c1", 0, 50)
        .await
        .unwrap();
    assert!(events
        .iter()
        .any(|e| e.kind == "message_deleted" && e.entity_id == "m1"));
    // Deleting again -> 404 message_not_found
    assert_eq!(
        storage
            .delete_message_atomic("r1", "c1", "m1", Utc::now())
            .await
            .unwrap_err()
            .code,
        "message_not_found"
    );
    // Re-publishing deleted publication_id -> 409 publication_cleared
    let mut replay_cleared = m1.clone();
    replay_cleared.id = "m1-cleared".into();
    assert_eq!(
        storage
            .publish_message_atomic("r1", "c1", &mut replay_cleared)
            .await
            .unwrap_err()
            .code,
        "publication_cleared"
    );
}

#[tokio::test]
async fn defer_delivery_atomic_defers_submitting_with_next_attempt_at_gating() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("defer_delivery.db");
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
                id: "s1".into(),
                name: "s1".into(),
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
                session_id: Some("s1".into()),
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

    let mut msg = Message {
        id: "m1".into(),
        publication_id: Some("pub-defer-1".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "User".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "hello".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: "d1".into(),
            target_member_id: "a1".into(),
            target_session_id: "s1".into(),
            client_message_id: "cm-1".into(),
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

    // Deferring while still `pending` (not `submitting`) must return false and emit no event.
    assert!(!storage
        .defer_delivery_atomic(
            "r1",
            "c1",
            "m1",
            "d1",
            "not submitting",
            now + chrono::Duration::seconds(30),
            now,
        )
        .await
        .unwrap());

    // Claim delivery -> transitions to `submitting`.
    let claimed = storage
        .claim_next_pending_delivery_in_channel("r1", "c1", &HashSet::new(), now)
        .await
        .unwrap()
        .expect("must claim pending delivery");
    assert_eq!(claimed.delivery.id, "d1");
    assert_eq!(claimed.delivery.status, DeliveryStatus::Submitting);

    let before_ev = storage.latest_event_id("r1", "c1").await.unwrap();
    let next_at = now + chrono::Duration::seconds(60);
    assert!(storage
        .defer_delivery_atomic(
            "r1",
            "c1",
            "m1",
            "d1",
            "等待当前会话轮次结束后投递",
            next_at,
            now,
        )
        .await
        .unwrap());

    // Delivery reverted to pending with retry note and delivery event recorded.
    let loaded = storage
        .find_message("r1", "c1", "m1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded.deliveries[0].status, DeliveryStatus::Pending);
    assert_eq!(
        loaded.deliveries[0].note.as_deref(),
        Some("等待当前会话轮次结束后投递")
    );
    let events = storage
        .list_room_events_after("r1", "c1", before_ev, 10)
        .await
        .unwrap();
    assert!(events
        .iter()
        .any(|e| e.kind == "delivery" && e.entity_id == "d1"));

    // Before `next_attempt_at`: gated out of claim!
    assert!(storage
        .claim_next_pending_delivery_in_channel(
            "r1",
            "c1",
            &HashSet::new(),
            now + chrono::Duration::seconds(10),
        )
        .await
        .unwrap()
        .is_none());

    // At/after `next_attempt_at`: eligible to claim again!
    let reclaimed = storage
        .claim_next_pending_delivery_in_channel(
            "r1",
            "c1",
            &HashSet::new(),
            next_at + chrono::Duration::seconds(1),
        )
        .await
        .unwrap()
        .expect("must re-claim after next_attempt_at");
    assert_eq!(reclaimed.delivery.id, "d1");
    assert_eq!(reclaimed.delivery.status, DeliveryStatus::Submitting);
}

#[tokio::test]
async fn codex_delivery_reconciliation_and_activation_lifecycle() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("codex_reconcile.db");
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

    for (sid, runtime) in [
        ("s-codex-1", "codex"),
        ("s-codex-busy", "codex"),
        ("s-claude", "claude"),
    ] {
        storage
            .upsert_session(
                "r1",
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
    for (mid, sid) in [
        ("a1", "s-codex-1"),
        ("a2", "s-codex-busy"),
        ("a3", "s-claude"),
    ] {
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
                    initials: mid.into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "runtime".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    let mut msg1 = Message {
        id: "m1".into(),
        publication_id: Some("pub-r1".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "User".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "msg 1".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into(), "a2".into(), "a3".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into(), "a2".into(), "a3".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![
            // Queued codex delivery eligible for activation
            Delivery {
                id: "d-queued".into(),
                target_member_id: "a1".into(),
                target_session_id: "s-codex-1".into(),
                client_message_id: "cm-queued".into(),
                status: DeliveryStatus::Queued,
                updated_at: now,
                deleted_at: None,
                queued_at: Some(now),
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: Some(QUEUED_NOTE.into()),
                queued_submission_id: Some("qs-1".into()),
                receipt: Some(serde_json::json!({})),
                error: None,
                submission_method: Some(SubmissionMethod::Queue),
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            },
            // Busy session: has a queued delivery AND another submitting delivery (in msg2)
            Delivery {
                id: "d-busy-q".into(),
                target_member_id: "a2".into(),
                target_session_id: "s-codex-busy".into(),
                client_message_id: "cm-busy-q".into(),
                status: DeliveryStatus::Queued,
                updated_at: now,
                deleted_at: None,
                queued_at: Some(now),
                received_at: None,
                received_item_id: None,
                received_turn_id: None,
                activation_attempted_at: None,
                note: None,
                queued_submission_id: Some("qs-busy".into()),
                receipt: Some(serde_json::json!({})),
                error: None,
                submission_method: Some(SubmissionMethod::Queue),
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            },
            // Non-codex unknown delivery must be ignored by list_unconfirmed_codex_inputs
            Delivery {
                id: "d-claude".into(),
                target_member_id: "a3".into(),
                target_session_id: "s-claude".into(),
                client_message_id: "cm-claude".into(),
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
                error: Some("uncertain".into()),
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            },
        ],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c1", &mut msg1)
        .await
        .unwrap();

    let mut msg2 = Message {
        id: "m2".into(),
        publication_id: Some("pub-r2".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "User".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "msg 2".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into(), "a2".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into(), "a2".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![
            // Unknown codex delivery to be recovered via confirm_delivery_queued_atomic
            Delivery {
                id: "d-unknown".into(),
                target_member_id: "a1".into(),
                target_session_id: "s-codex-1".into(),
                client_message_id: "cm-unknown".into(),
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
                error: Some(INTERRUPTED_SUBMISSION_ERROR.into()),
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            },
            // Submitting delivery on s-codex-busy blocks activation candidates for s-codex-busy
            Delivery {
                id: "d-busy-sub".into(),
                target_member_id: "a2".into(),
                target_session_id: "s-codex-busy".into(),
                client_message_id: "cm-busy-sub".into(),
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
            },
        ],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_atomic("r1", "c1", &mut msg2)
        .await
        .unwrap();

    // 1. list_unconfirmed_codex_inputs returns only codex queued/unknown inputs, not claude.
    let unconfirmed = storage.list_unconfirmed_codex_inputs().await.unwrap();
    assert!(!unconfirmed.contains_key("s-claude"));
    assert_eq!(
        unconfirmed.get("s-codex-1"),
        Some(&vec!["cm-queued".to_string(), "cm-unknown".to_string()])
    );
    assert_eq!(
        unconfirmed.get("s-codex-busy"),
        Some(&vec!["cm-busy-q".to_string()])
    );

    // 2. list_queued_activation_candidates excludes busy session and excluded_sessions.
    let cands = storage
        .list_queued_activation_candidates(&HashSet::new(), now)
        .await
        .unwrap();
    assert_eq!(
        cands,
        vec![QueuedActivationCandidate {
            room_id: "r1".into(),
            channel_id: "c1".into(),
            delivery_id: "d-queued".into(),
            target_session_id: "s-codex-1".into(),
            queued_submission_id: "qs-1".into(),
            client_message_id: "cm-queued".into(),
        }]
    );
    let excluded: HashSet<String> = ["s-codex-1".to_string()].into_iter().collect();
    assert!(storage
        .list_queued_activation_candidates(&excluded, now)
        .await
        .unwrap()
        .is_empty());

    // 3. claim_activation_atomic succeeds once, sets activation_attempted_at, emits event,
    // and prevents duplicate activation.
    let ev_before = storage.latest_event_id("r1", "c1").await.unwrap();
    assert!(storage
        .claim_activation_atomic("r1", "c1", "s-codex-1", "qs-1", Some("cm-queued"), now)
        .await
        .unwrap());
    assert!(!storage
        .claim_activation_atomic("r1", "c1", "s-codex-1", "qs-1", Some("cm-queued"), now)
        .await
        .unwrap());
    assert!(storage
        .list_queued_activation_candidates(&HashSet::new(), now)
        .await
        .unwrap()
        .is_empty());
    let events = storage
        .list_room_events_after("r1", "c1", ev_before, 20)
        .await
        .unwrap();
    assert!(events
        .iter()
        .any(|e| e.kind == "delivery" && e.entity_id == "d-queued"));

    // 4. set_delivery_note_atomic updates note & updated_at and appends delivery event.
    let ev_note = storage.latest_event_id("r1", "c1").await.unwrap();
    assert!(storage
        .set_delivery_note_atomic(
            "s-codex-1",
            "cm-queued",
            "已请求启动原队列首项，等待接收确认",
            now + chrono::Duration::seconds(1),
        )
        .await
        .unwrap());
    let loaded_m1 = storage
        .find_message("r1", "c1", "m1")
        .await
        .unwrap()
        .unwrap();
    let d_q = loaded_m1
        .deliveries
        .iter()
        .find(|d| d.id == "d-queued")
        .unwrap();
    assert_eq!(
        d_q.note.as_deref(),
        Some("已请求启动原队列首项，等待接收确认")
    );
    assert!(d_q.activation_attempted_at.is_some());
    assert!(!storage
        .list_room_events_after("r1", "c1", ev_note, 10)
        .await
        .unwrap()
        .is_empty());

    // 5. confirm_delivery_queued_atomic recovers unknown delivery to queued with stripped
    // receipt metadata and clears error.
    let receipt = serde_json::json!({
        "id": "qs-recovered",
        "clientUserMessageId": "cm-unknown",
        "extra": "meta",
        "input": [{"type": "text"}]
    });
    assert!(storage
        .confirm_delivery_queued_atomic(
            "s-codex-1",
            "cm-unknown",
            "qs-recovered",
            &receipt,
            now + chrono::Duration::seconds(2),
        )
        .await
        .unwrap());
    // Already queued -> second call returns false
    assert!(!storage
        .confirm_delivery_queued_atomic(
            "s-codex-1",
            "cm-unknown",
            "qs-recovered",
            &receipt,
            now + chrono::Duration::seconds(3),
        )
        .await
        .unwrap());
    let loaded_m2 = storage
        .find_message("r1", "c1", "m2")
        .await
        .unwrap()
        .unwrap();
    let d_u = loaded_m2
        .deliveries
        .iter()
        .find(|d| d.id == "d-unknown")
        .unwrap();
    assert_eq!(d_u.status, DeliveryStatus::Queued);
    assert_eq!(d_u.submission_method, Some(SubmissionMethod::Queue));
    assert_eq!(d_u.queued_submission_id.as_deref(), Some("qs-recovered"));
    assert_eq!(d_u.error, None);
    assert_eq!(d_u.note.as_deref(), Some(QUEUED_NOTE));
    assert_eq!(d_u.receipt, Some(serde_json::json!({ "extra": "meta" })));

    // Recovered queued delivery is now an activation candidate at/after now+2s!
    let cands_after = storage
        .list_queued_activation_candidates(&HashSet::new(), now + chrono::Duration::seconds(2))
        .await
        .unwrap();
    assert_eq!(cands_after.len(), 1);
    assert_eq!(cands_after[0].delivery_id, "d-unknown");

    // 6. confirm_delivery_received_atomic transitions queued delivery to received, clearing
    // error/note and writing a delivery room event.
    let ev_recv = storage.latest_event_id("r1", "c1").await.unwrap();
    assert!(storage
        .confirm_delivery_received_atomic(
            "s-codex-1",
            "cm-queued",
            "item-99",
            "turn-99",
            now + chrono::Duration::seconds(4),
        )
        .await
        .unwrap());
    // Already received -> idempotently returns false
    assert!(!storage
        .confirm_delivery_received_atomic(
            "s-codex-1",
            "cm-queued",
            "item-99",
            "turn-99",
            now + chrono::Duration::seconds(5),
        )
        .await
        .unwrap());
    let loaded_m1_after = storage
        .find_message("r1", "c1", "m1")
        .await
        .unwrap()
        .unwrap();
    let d_recv = loaded_m1_after
        .deliveries
        .iter()
        .find(|d| d.id == "d-queued")
        .unwrap();
    assert_eq!(d_recv.status, DeliveryStatus::Received);
    assert_eq!(d_recv.received_item_id.as_deref(), Some("item-99"));
    assert_eq!(d_recv.received_turn_id.as_deref(), Some("turn-99"));
    assert_eq!(d_recv.note, None);
    assert_eq!(d_recv.error, None);
    assert!(d_recv.received_at.is_some());
    assert!(storage
        .list_room_events_after("r1", "c1", ev_recv, 10)
        .await
        .unwrap()
        .iter()
        .any(|e| e.kind == "delivery" && e.entity_id == "d-queued"));

    // Confirmed delivery disappears from list_unconfirmed_codex_inputs.
    let unconfirmed_after = storage.list_unconfirmed_codex_inputs().await.unwrap();
    assert_eq!(
        unconfirmed_after.get("s-codex-1"),
        Some(&vec!["cm-unknown".to_string()])
    );
}

#[tokio::test]
async fn cross_channel_message_publish_hydrate_serde_claim_and_session_lookup() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("cross_channel.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    for (rid, ws) in [("r1", "/tmp/r1"), ("r2", "/tmp/r2")] {
        storage
            .insert_room(&Room {
                id: rid.into(),
                name: rid.into(),
                workspace_path: ws.into(),
                raw_workspace_path: ws.into(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
    }

    for (cid, rid, name, is_default, wk, created_offset) in [
        ("c1", "r1", "main", true, WorkspaceKind::Existing, 0),
        ("c2", "r1", "wt-feature", false, WorkspaceKind::Worktree, 1),
        ("c3", "r1", "old-wt", false, WorkspaceKind::Worktree, 2),
        ("r2c1", "r2", "other-main", true, WorkspaceKind::Existing, 0),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: rid.into(),
                name: name.into(),
                description: String::new(),
                working_path: format!("/tmp/{rid}/{cid}"),
                is_default,
                status: ChannelStatus::Active,
                workspace_kind: wk,
                branch: (wk == WorkspaceKind::Worktree).then(|| format!("conflua/{name}")),
                base_branch: None,
                base_commit: None,
                created_at: Some(now + chrono::Duration::seconds(created_offset)),
                archived_at: None,
            })
            .await
            .unwrap();
    }

    for (rid, sid) in [("r1", "s1"), ("r1", "s2"), ("r1", "s_old"), ("r2", "s1")] {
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

    let mk_member =
        |id: &str, name: &str, kind: MemberKind, sid: Option<&str>, mode: HostingMode| Member {
            id: id.into(),
            kind,
            session_id: sid.map(str::to_string),
            group_id: None,
            name: name.into(),
            initials: "X".into(),
            presence: Presence::Available,
            activity: String::new(),
            activity_source: "codex".into(),
            observed_at: Some(now),
            deleted_at: None,
            hosting_mode: mode,
            last_external_seen_at: None,
        };
    storage
        .insert_member(
            "r1",
            "c1",
            &mk_member("u1", "用户", MemberKind::Human, None, HostingMode::Managed),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            "r1",
            "c1",
            &mk_member(
                "a1",
                "Alpha",
                MemberKind::Agent,
                Some("s1"),
                HostingMode::Managed,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            "r1",
            "c2",
            &mk_member("u2", "用户", MemberKind::Human, None, HostingMode::Managed),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            "r1",
            "c2",
            &mk_member(
                "a1_c2",
                "AlphaC2",
                MemberKind::Agent,
                Some("s1"),
                HostingMode::Managed,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            "r1",
            "c2",
            &mk_member(
                "a2",
                "Beta",
                MemberKind::Agent,
                Some("s2"),
                HostingMode::Managed,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            "r1",
            "c2",
            &mk_member(
                "a2_pull",
                "PullBot",
                MemberKind::Agent,
                Some("s_old"),
                HostingMode::External,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            "r1",
            "c3",
            &mk_member(
                "a_old",
                "OldAgent",
                MemberKind::Agent,
                Some("s_old"),
                HostingMode::Managed,
            ),
        )
        .await
        .unwrap();
    storage
        .insert_member(
            "r2",
            "r2c1",
            &mk_member(
                "r2_a1",
                "OtherAlpha",
                MemberKind::Agent,
                Some("s1"),
                HostingMode::Managed,
            ),
        )
        .await
        .unwrap();

    // Verify list_room_active_members_by_session_id ordering and room isolation.
    let s1_members = storage
        .list_room_active_members_by_session_id("r1", "S1")
        .await
        .unwrap();
    assert_eq!(
        s1_members
            .iter()
            .map(|r| (
                r.channel_id.as_str(),
                r.channel_name.as_str(),
                r.is_default,
                r.member.id.as_str()
            ))
            .collect::<Vec<_>>(),
        vec![
            ("c1", "main", true, "a1"),
            ("c2", "wt-feature", false, "a1_c2")
        ]
    );
    assert!(storage
        .list_room_active_members_by_session_id("r1", "   ")
        .await
        .unwrap()
        .is_empty());

    let mk_delivery =
        |id: &str, mid: &str, sid: &str, mode: DeliveryMode, status: DeliveryStatus| Delivery {
            id: id.into(),
            target_member_id: mid.into(),
            target_session_id: sid.into(),
            client_message_id: format!("cm-{id}"),
            status,
            updated_at: now,
            deleted_at: None,
            queued_at: (status == DeliveryStatus::Queued).then_some(now),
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
            delivery_mode: mode,
        };

    // 1. Same-channel message in c1: sender_channel_id/name must stay None and absent from JSON.
    let mut same_msg = Message {
        id: "m_same".into(),
        publication_id: Some("pub-same".into()),
        seq: 0,
        sender_id: "u1".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "same channel hi".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a1".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a1".into()],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![mk_delivery(
            "d_same",
            "a1",
            "s1",
            DeliveryMode::Push,
            DeliveryStatus::Pending,
        )],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_active_atomic("r1", "c1", &mut same_msg)
        .await
        .unwrap();
    let loaded_same = storage
        .find_message("r1", "c1", "m_same")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded_same.sender_name, "用户");
    assert_eq!(loaded_same.sender_channel_id, None);
    assert_eq!(loaded_same.sender_channel_name, None);
    let same_json = serde_json::to_value(&loaded_same).unwrap();
    assert!(same_json.get("senderChannelId").is_none());
    assert!(same_json.get("senderChannelName").is_none());
    let roundtrip_same: Message = serde_json::from_value(same_json).unwrap();
    assert_eq!(roundtrip_same.sender_channel_id, None);
    assert_eq!(roundtrip_same.sender_channel_name, None);

    let claimed_same = storage
        .claim_next_pending_delivery_in_channel("r1", "c1", &HashSet::new(), now)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed_same.sender_name, "用户");
    assert_eq!(claimed_same.sender_channel_id, None);

    // 2. Cross-channel message from c1/a1 -> c2/a2 + pull inbox target c2/a2_pull.
    let mut cross_msg = Message {
        id: "m_cross".into(),
        publication_id: Some("pub-cross-1".into()),
        seq: 0,
        sender_id: "a1".into(),
        sender_name: "Alpha".into(),
        sender_channel_id: Some("c1".into()),
        sender_channel_name: Some("main".into()),
        content: "@Beta start worktree".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a2".into(), "a2_pull".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a2".into(), "a2_pull".into()],
        reply_to_message_id: None,
        created_at: now + chrono::Duration::seconds(1),
        deliveries: vec![
            mk_delivery(
                "d_cross_push",
                "a2",
                "s2",
                DeliveryMode::Push,
                DeliveryStatus::Pending,
            ),
            mk_delivery(
                "d_cross_pull",
                "a2_pull",
                "s_old",
                DeliveryMode::Pull,
                DeliveryStatus::Queued,
            ),
        ],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    let created = storage
        .publish_message_active_atomic("r1", "c2", &mut cross_msg)
        .await
        .unwrap();
    assert!(matches!(created, PublishOutcome::Created(ref m) if m.seq == 1));

    // Idempotent replay resolves sender_channel_id/name properly.
    let replay = storage
        .publish_message_active_atomic("r1", "c2", &mut cross_msg.clone())
        .await
        .unwrap();
    match replay {
        PublishOutcome::Existing(m) => {
            assert_eq!(m.sender_name, "Alpha");
            assert_eq!(m.sender_channel_id.as_deref(), Some("c1"));
            assert_eq!(m.sender_channel_name.as_deref(), Some("main"));
        }
        PublishOutcome::Created(_) => panic!("expected idempotent Existing outcome"),
    }

    // Publication state lookup hydrates cross-channel provenance.
    let pub_state = storage
        .find_publication_state("r1", "c2", "a1", "pub-cross-1")
        .await
        .unwrap()
        .unwrap();
    match pub_state {
        PublicationRecord::Active(m) => {
            assert_eq!(m.sender_name, "Alpha");
            assert_eq!(m.sender_channel_id.as_deref(), Some("c1"));
            assert_eq!(m.sender_channel_name.as_deref(), Some("main"));
            let cross_json = serde_json::to_value(&*m).unwrap();
            assert_eq!(
                cross_json.get("senderChannelId").and_then(|v| v.as_str()),
                Some("c1")
            );
            assert_eq!(
                cross_json.get("senderChannelName").and_then(|v| v.as_str()),
                Some("main")
            );
        }
        PublicationRecord::Cleared => panic!("expected Active publication"),
    }

    // Also add a same-channel message in c2 to test mixed-page hydration.
    let mut c2_same_msg = Message {
        id: "m_c2_same".into(),
        publication_id: Some("pub-c2-same".into()),
        seq: 0,
        sender_id: "u2".into(),
        sender_name: "用户".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "local c2 message".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a2".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a2".into()],
        reply_to_message_id: None,
        created_at: now + chrono::Duration::seconds(2),
        deliveries: vec![],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_active_atomic("r1", "c2", &mut c2_same_msg)
        .await
        .unwrap();

    let win = storage
        .select_message_window(
            "r1",
            "c2",
            &MessageFilter {
                limit: 10,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(win.len(), 2);
    assert_eq!(win[0].id, "m_cross");
    assert_eq!(win[0].sender_name, "Alpha");
    assert_eq!(win[0].sender_channel_id.as_deref(), Some("c1"));
    assert_eq!(win[0].sender_channel_name.as_deref(), Some("main"));
    assert_eq!(win[1].id, "m_c2_same");
    assert_eq!(win[1].sender_name, "用户");
    assert_eq!(win[1].sender_channel_id, None);
    assert_eq!(win[1].sender_channel_name, None);

    // Queue page & pull inbox hydrate cross-channel provenance.
    let qpage = storage
        .select_active_queue_page("r1", "c2", None, None, 10)
        .await
        .unwrap();
    assert_eq!(qpage.messages.len(), 1);
    assert_eq!(qpage.messages[0].sender_channel_id.as_deref(), Some("c1"));
    assert_eq!(
        qpage.messages[0].sender_channel_name.as_deref(),
        Some("main")
    );

    let inbox = storage
        .list_member_inbox("r1", "c2", "a2_pull", 10, false)
        .await
        .unwrap();
    assert_eq!(inbox.items.len(), 1);
    assert_eq!(inbox.items[0].message.sender_name, "Alpha");
    assert_eq!(
        inbox.items[0].message.sender_channel_id.as_deref(),
        Some("c1")
    );
    assert_eq!(
        inbox.items[0].message.sender_channel_name.as_deref(),
        Some("main")
    );

    // Claiming cross-channel delivery resolves sender_name from c1 and sets sender_channel_id.
    let claimed_cross = storage
        .claim_next_pending_delivery_in_channel("r1", "c2", &HashSet::new(), now)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed_cross.sender_id, "a1");
    assert_eq!(claimed_cross.sender_name, "Alpha");
    assert_eq!(claimed_cross.sender_channel_id.as_deref(), Some("c1"));

    // 3. Deleted sender + archived/soft-deleted source channel keep historical names.
    let mut old_cross = Message {
        id: "m_old_cross".into(),
        publication_id: Some("pub-old-cross".into()),
        seq: 0,
        sender_id: "a_old".into(),
        sender_name: "OldAgent".into(),
        sender_channel_id: Some("c3".into()),
        sender_channel_name: Some("old-wt".into()),
        content: "from archived channel".into(),
        capabilities: vec![],
        mentioned_member_ids: vec!["a2".into()],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec!["a2".into()],
        reply_to_message_id: None,
        created_at: now + chrono::Duration::seconds(3),
        deliveries: vec![],
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta: None,
    };
    storage
        .publish_message_active_atomic("r1", "c2", &mut old_cross)
        .await
        .unwrap();
    storage
        .delete_member("r1", "c3", "a_old", now)
        .await
        .unwrap();
    let mut c3 = storage.find_channel("c3").await.unwrap().unwrap();
    c3.status = ChannelStatus::Archived;
    c3.archived_at = Some(now);
    storage.update_channel(&c3).await.unwrap();

    // Archived channel member c3/a_old must no longer appear; only active c2/a2_pull remains.
    let s_old_members = storage
        .list_room_active_members_by_session_id("r1", "s_old")
        .await
        .unwrap();
    assert_eq!(
        s_old_members
            .iter()
            .map(|r| (r.channel_id.as_str(), r.member.id.as_str()))
            .collect::<Vec<_>>(),
        vec![("c2", "a2_pull")]
    );

    let loaded_archived = storage
        .find_message_by_seq("r1", "c2", 3)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded_archived.sender_name, "OldAgent");
    assert_eq!(loaded_archived.sender_channel_id.as_deref(), Some("c3"));
    assert_eq!(
        loaded_archived.sender_channel_name.as_deref(),
        Some("old-wt")
    );

    storage.delete_channel("r1", "c3", now).await.unwrap();
    let loaded_deleted = storage
        .find_message("r1", "c2", "m_old_cross")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded_deleted.sender_name, "OldAgent");
    assert_eq!(loaded_deleted.sender_channel_id.as_deref(), Some("c3"));
    assert_eq!(
        loaded_deleted.sender_channel_name.as_deref(),
        Some("old-wt")
    );
}
