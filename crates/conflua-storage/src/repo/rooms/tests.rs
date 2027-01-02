use chrono::Utc;
use conflua_domain::models::{
    Channel, ChannelStatus, Delivery, DeliveryStatus, HostingMode, Member, MemberContextQuery,
    MemberKind, Message, Presence, Room, RoomKind, Session, WorkspaceKind,
};
use tempfile::tempdir;

use crate::pool::DbPool;
use crate::repo::Storage;
use crate::{migrate_sqlite, open_sqlite_pool};

async fn setup_storage() -> (tempfile::TempDir, Storage) {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rooms-test.db");
    let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    (dir, Storage::new(DbPool::Sqlite(pool)))
}

#[tokio::test]
async fn clear_channel_atomic_soft_deletes_messages_deliveries_context_and_appends_event() {
    let (_dir, storage) = setup_storage().await;
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "Room 1".into(),
            workspace_path: "/tmp/r1".into(),
            raw_workspace_path: "/tmp/r1".into(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    for (cid, is_default) in [("c1", true), ("c2", false)] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: "r1".into(),
                name: cid.into(),
                description: String::new(),
                working_path: "/tmp/r1".into(),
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
    storage
        .upsert_session(
            "r1",
            &Session {
                id: "sess-1".into(),
                name: "s1".into(),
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
    for (cid, mid) in [("c1", "m1"), ("c2", "m2")] {
        storage
            .insert_member(
                "r1",
                cid,
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-1".into()),
                    group_id: None,
                    name: mid.into(),
                    initials: "M".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    let mut msg1 = Message {
        id: "msg1".into(),
        publication_id: Some("pub1".into()),
        seq: 0,
        sender_id: "m1".into(),
        sender_name: "m1".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "hello c1".into(),
        capabilities: vec![],
        mentioned_member_ids: vec![],
        mentioned_group_ids: vec![],
        group_mentions: vec![],
        recipient_ids: vec![],
        reply_to_message_id: None,
        created_at: now,
        deliveries: vec![Delivery {
            id: "del1".into(),
            target_member_id: "m1".into(),
            target_session_id: "sess-1".into(),
            client_message_id: "cm1".into(),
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
    let mut msg2 = Message {
        id: "msg2".into(),
        publication_id: Some("pub2".into()),
        seq: 0,
        sender_id: "m2".into(),
        sender_name: "m2".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "hello c2".into(),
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
        .publish_message_atomic("r1", "c1", &mut msg1)
        .await
        .unwrap();
    storage
        .publish_message_atomic("r1", "c2", &mut msg2)
        .await
        .unwrap();
    storage
        .record_context_query(&MemberContextQuery {
            id: "q1".into(),
            room_id: "r1".into(),
            channel_id: "c1".into(),
            member_id: "m1".into(),
            message_id: Some("msg1".into()),
            keyword: None,
            before_seq: None,
            after_seq: None,
            page_limit: 50,
            provided_at: now,
            message_ids: vec!["msg1".into()],
        })
        .await
        .unwrap();

    let before_event = storage.latest_event_id("r1", "c1").await.unwrap();
    let cleared = storage
        .clear_channel_atomic("r1", "c1", Utc::now(), &[])
        .await
        .unwrap();
    assert_eq!(cleared.removed_messages, 1);
    assert_eq!(cleared.removed_deliveries, 1);
    assert_eq!(cleared.removed_context_queries, 1);
    assert_eq!(cleared.removed_members, 0);
    assert!(cleared.clear_event_id > before_event);

    assert_eq!(storage.count_messages("r1", "c1").await.unwrap(), 0);
    assert_eq!(storage.count_messages("r1", "c2").await.unwrap(), 1);
    assert!(storage
        .has_clear_event_after("r1", "c1", before_event)
        .await
        .unwrap());
    let delivery_counts = storage.delivery_status_counts("r1", "c1").await.unwrap();
    assert!(delivery_counts.is_empty());

    // Subsequent clear is idempotent with 0 deletions
    let second = storage
        .clear_channel_atomic("r1", "c1", Utc::now(), &[])
        .await
        .unwrap();
    assert_eq!(second.removed_messages, 0);
    assert_eq!(second.removed_deliveries, 0);
    assert_eq!(second.removed_context_queries, 0);

    // Next published message gets monotonic seq = 2
    let mut msg3 = Message {
        id: "msg3".into(),
        publication_id: Some("pub3".into()),
        seq: 0,
        sender_id: "m1".into(),
        sender_name: "m1".into(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: "after clear".into(),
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
        .publish_message_atomic("r1", "c1", &mut msg3)
        .await
        .unwrap();
    assert_eq!(msg3.seq, 2);
    storage.pool().close().await;
}

#[tokio::test]
async fn delete_channel_and_room_atomic_track_session_bindings() {
    let (_dir, storage) = setup_storage().await;
    let now = Utc::now();
    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "Room 1".into(),
            workspace_path: "/tmp/r1".into(),
            raw_workspace_path: "/tmp/r1".into(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    for (cid, is_default) in [("c1", true), ("c2", false)] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: "r1".into(),
                name: cid.into(),
                description: String::new(),
                working_path: "/tmp/r1".into(),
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
    storage
        .upsert_session(
            "r1",
            &Session {
                id: "shared-sess".into(),
                name: "s".into(),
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
    for (cid, mid) in [("c1", "m1"), ("c2", "m2")] {
        storage
            .insert_member(
                "r1",
                cid,
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some("shared-sess".into()),
                    group_id: None,
                    name: mid.into(),
                    initials: "M".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    // Delete c2 -> returns ["shared-sess"], but c1 still holds active binding
    let sids = storage
        .delete_channel_atomic("r1", "c2", Utc::now(), false)
        .await
        .unwrap();
    assert_eq!(sids, vec!["shared-sess"]);
    assert!(storage
        .has_active_session_bindings("shared-sess")
        .await
        .unwrap());

    // Delete r1 -> returns ["shared-sess"], now 0 active bindings remain
    let room_sids = storage.delete_room_atomic("r1", Utc::now()).await.unwrap();
    assert_eq!(room_sids, vec!["shared-sess"]);
    assert!(!storage
        .has_active_session_bindings("shared-sess")
        .await
        .unwrap());
    storage.pool().close().await;
}

#[tokio::test]
async fn create_room_atomic_list_channels_sorting_offline_and_clear_member_events() {
    let (_dir, storage) = setup_storage().await;
    let t0 = Utc::now();

    let room = Room {
        id: "r_atom".into(),
        name: "Atomic Room".into(),
        workspace_path: "/tmp/atom-room".into(),
        raw_workspace_path: "/tmp/atom-room".into(),
        description: String::new(),
        created_at: Some(t0),
        archived_at: None,
        repository_key: None,
        room_kind: conflua_domain::models::RoomKind::Project,
    };
    let default_ch = Channel {
        id: "c_def".into(),
        room_id: "r_atom".into(),
        name: "默认".into(),
        description: String::new(),
        working_path: "/tmp/atom-room".into(),
        is_default: true,
        status: ChannelStatus::Active,
        workspace_kind: WorkspaceKind::Existing,
        branch: None,
        base_branch: None,
        base_commit: None,
        created_at: Some(t0),
        archived_at: None,
    };
    let human = Member {
        id: "m_human".into(),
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
        hosting_mode: HostingMode::Managed,
        last_external_seen_at: None,
    };
    storage
        .create_room_atomic(&room, &default_ch, &human, "/tmp/atom-room")
        .await
        .unwrap();

    // Duplicate workspace -> 409 workspace_room_exists
    let dup_err = storage
        .create_room_atomic(&room, &default_ch, &human, "/tmp/atom-room")
        .await
        .unwrap_err();
    assert_eq!(dup_err.code, "workspace_room_exists");

    // Initial room + member events exist in default channel
    let init_events = storage
        .list_room_events_after("r_atom", "c_def", 0, 50)
        .await
        .unwrap();
    assert!(init_events
        .iter()
        .any(|e| e.kind == "room" && e.entity_id == "r_atom"));
    assert!(init_events
        .iter()
        .any(|e| e.kind == "member" && e.entity_id == "m_human"));

    // Create channels and test archived / all sorting
    for (cid, name, offset_sec, status, arch_sec) in [
        ("c_act1", "A1", 1, ChannelStatus::Active, None),
        ("c_arch1", "AR1", 2, ChannelStatus::Archived, Some(10)),
        ("c_arch2", "AR2", 3, ChannelStatus::Archived, Some(20)),
    ] {
        let mut ch = Channel {
            id: cid.into(),
            room_id: "r_atom".into(),
            name: name.into(),
            description: String::new(),
            working_path: "/tmp/atom-room".into(),
            is_default: false,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(t0 + chrono::Duration::seconds(offset_sec)),
            archived_at: None,
        };
        storage.insert_channel(&ch).await.unwrap();
        if status == ChannelStatus::Archived {
            ch.status = ChannelStatus::Archived;
            ch.archived_at = arch_sec.map(|s| t0 + chrono::Duration::seconds(s));
            storage.update_channel(&ch).await.unwrap();
        }
    }
    let archived = storage
        .list_channels("r_atom", Some("archived"))
        .await
        .unwrap();
    assert_eq!(
        archived.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["c_arch2", "c_arch1"]
    );
    let all = storage.list_channels("r_atom", Some("all")).await.unwrap();
    assert_eq!(
        all.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["c_def", "c_act1", "c_arch2", "c_arch1"]
    );

    // mark_channel_sessions_offline updates runtime activity & emits member + session events
    storage
        .upsert_session(
            "r_atom",
            &Session {
                id: "sess-claude".into(),
                name: "claude".into(),
                provider: "claude".into(),
                runtime: "claude".into(),
                model: None,
                reasoning_effort: None,
                presence: Presence::Available,
                observed_at: Some(t0),
                can_rename: false,
            },
        )
        .await
        .unwrap();
    for (cid, mid) in [("c_def", "m_cl_def"), ("c_act1", "m_cl_act1")] {
        storage
            .insert_member(
                "r_atom",
                cid,
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-claude".into()),
                    group_id: None,
                    name: mid.into(),
                    initials: "C".into(),
                    presence: Presence::Available,
                    activity: "running".into(),
                    activity_source: "claude".into(),
                    observed_at: Some(t0),
                    deleted_at: None,
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }
    let ev_before_off = storage.latest_event_id("r_atom", "c_act1").await.unwrap();
    storage
        .mark_channel_sessions_offline("r_atom", "c_act1", &["sess-claude".to_string()], Utc::now())
        .await
        .unwrap();
    let m_after = storage
        .find_member("r_atom", "c_act1", "m_cl_act1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(m_after.presence, Presence::Offline);
    assert!(m_after.activity.contains("Claude Code"));
    assert_eq!(m_after.activity_source, "claude");
    let off_events = storage
        .list_room_events_after("r_atom", "c_act1", ev_before_off, 50)
        .await
        .unwrap();
    assert!(off_events
        .iter()
        .any(|e| e.kind == "member" && e.entity_id == "m_cl_act1"));
    assert!(off_events
        .iter()
        .any(|e| e.kind == "session" && e.entity_id == "sess-claude"));

    // clear_channel_atomic retiring m_cl_act1 emits member event in c_act1 & session event in c_def
    let ev_def_before = storage.latest_event_id("r_atom", "c_def").await.unwrap();
    let cleared = storage
        .clear_channel_atomic("r_atom", "c_act1", Utc::now(), &["m_cl_act1".to_string()])
        .await
        .unwrap();
    assert_eq!(cleared.removed_members, 1);
    let def_events = storage
        .list_room_events_after("r_atom", "c_def", ev_def_before, 50)
        .await
        .unwrap();
    assert!(def_events
        .iter()
        .any(|e| e.kind == "session" && e.entity_id == "sess-claude"));

    storage.pool().close().await;
}

#[tokio::test]
async fn ensure_default_direct_room_is_idempotent_and_repairs_default_channel() {
    let (dir, storage) = setup_storage().await;
    let chats_dir = dir.path().join("user-root").join("chats");
    assert!(!chats_dir.exists());

    // First bootstrap creates directory, direct room, default channel, and human member.
    let first = storage
        .ensure_default_direct_room(&chats_dir)
        .await
        .unwrap();
    assert!(chats_dir.is_dir());
    assert_eq!(first.name, "Chats");
    assert_eq!(first.description, "");
    assert!(first.repository_key.is_none());
    assert_eq!(first.room_kind, RoomKind::Direct);
    assert!(first.is_direct());
    assert!(first.is_system());

    let canonical_chats_raw = std::fs::canonicalize(&chats_dir)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    let canonical_chats = canonical_chats_raw
        .strip_prefix("//?/UNC/")
        .map(|rest| format!("//{rest}"))
        .or_else(|| canonical_chats_raw.strip_prefix("//?/").map(str::to_string))
        .unwrap_or(canonical_chats_raw);
    assert_eq!(first.workspace_path, canonical_chats);

    let channels = storage.list_channels(&first.id, Some("all")).await.unwrap();
    assert_eq!(channels.len(), 1);
    assert!(channels[0].is_default);
    assert_eq!(channels[0].status, ChannelStatus::Active);

    let members = storage
        .list_members(&first.id, &channels[0].id, false)
        .await
        .unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].kind, MemberKind::Human);

    // Second bootstrap is strictly idempotent.
    let second = storage
        .ensure_default_direct_room(&chats_dir)
        .await
        .unwrap();
    assert_eq!(second.id, first.id);
    assert_eq!(storage.list_rooms().await.unwrap().len(), 1);
    assert_eq!(
        storage
            .list_channels(&first.id, Some("all"))
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        storage
            .list_members(&first.id, &channels[0].id, false)
            .await
            .unwrap()
            .len(),
        1
    );

    // Archiving default channel is repaired on next bootstrap.
    let mut archived_ch = channels[0].clone();
    archived_ch.status = ChannelStatus::Archived;
    archived_ch.archived_at = Some(Utc::now());
    storage.update_channel(&archived_ch).await.unwrap();

    let third = storage
        .ensure_default_direct_room(&chats_dir)
        .await
        .unwrap();
    assert_eq!(third.id, first.id);
    let repaired = storage.list_channels(&first.id, Some("all")).await.unwrap();
    assert_eq!(repaired.len(), 1);
    assert_eq!(repaired[0].status, ChannelStatus::Active);
    assert!(repaired[0].archived_at.is_none());

    storage.pool().close().await;
}

#[tokio::test]
async fn ensure_default_direct_room_promotes_legacy_same_path_project_room() {
    let (dir, storage) = setup_storage().await;
    let chats_dir = dir.path().join("legacy-root").join("chats");
    std::fs::create_dir_all(&chats_dir).unwrap();
    // Use the un-canonicalized path string to verify symlink/lexical matching too.
    let raw_chats_path = chats_dir.to_string_lossy().replace('\\', "/");

    let now = Utc::now();
    storage
        .insert_room(&Room {
            id: "r_legacy".into(),
            name: "My Old Chats".into(),
            workspace_path: raw_chats_path.clone(),
            raw_workspace_path: raw_chats_path.clone(),
            description: "legacy".into(),
            created_at: Some(now),
            archived_at: None,
            repository_key: Some("repo-key-should-clear".into()),
            room_kind: RoomKind::Project,
        })
        .await
        .unwrap();
    storage
        .insert_channel(&Channel {
            id: "c_legacy".into(),
            room_id: "r_legacy".into(),
            name: "默认".into(),
            description: String::new(),
            working_path: raw_chats_path,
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

    let promoted = storage
        .ensure_default_direct_room(&chats_dir)
        .await
        .unwrap();
    assert_eq!(promoted.id, "r_legacy");
    assert_eq!(promoted.room_kind, RoomKind::Direct);
    assert!(promoted.is_direct());
    assert!(promoted.repository_key.is_none());

    // Only 1 room exists, persisted as direct, and default channel has a fixed human member.
    let rooms = storage.list_rooms().await.unwrap();
    assert_eq!(rooms.len(), 1);
    assert_eq!(rooms[0].id, "r_legacy");
    assert_eq!(rooms[0].room_kind, RoomKind::Direct);

    let members = storage
        .list_members("r_legacy", "c_legacy", false)
        .await
        .unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].kind, MemberKind::Human);

    storage.pool().close().await;
}

#[tokio::test]
async fn ensure_default_direct_room_revives_soft_deleted_human_and_matches_unnormalized_legacy_path(
) {
    let (dir, storage) = setup_storage().await;
    let chats_dir = dir.path().join("revive-root").join("chats");
    std::fs::create_dir_all(&chats_dir).unwrap();

    // Store an unnormalized legacy path (extra "." segment + trailing slash).
    let unnormalized = format!("{}/./", chats_dir.to_string_lossy().replace('\\', "/"));
    let now = Utc::now();
    storage
        .insert_room(&Room {
            id: "r_legacy_unnorm".into(),
            name: "Legacy Unnormalized".into(),
            workspace_path: unnormalized.clone(),
            raw_workspace_path: unnormalized.clone(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: RoomKind::Project,
        })
        .await
        .unwrap();
    storage
        .insert_channel(&Channel {
            id: "c_legacy_unnorm".into(),
            room_id: "r_legacy_unnorm".into(),
            name: "默认".into(),
            description: String::new(),
            working_path: unnormalized,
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
            "r_legacy_unnorm",
            "c_legacy_unnorm",
            &Member {
                id: "m_human_soft_del".into(),
                kind: MemberKind::Human,
                session_id: None,
                group_id: None,
                name: "用户".into(),
                initials: "用户".into(),
                presence: Presence::Offline,
                activity: "old".into(),
                activity_source: "user".into(),
                observed_at: None,
                deleted_at: Some(now),
                hosting_mode: HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();

    // Mark the human row as soft-deleted in SQLite (simulating legacy DB state that still
    // occupies the unconditional `members_human` unique index).
    if let DbPool::Sqlite(ref pool) = storage.pool() {
        sqlx::query("UPDATE members SET is_deleted = 1, deleted_at = '2026-01-01T00:00:00Z' WHERE id = 'm_human_soft_del'")
            .execute(pool)
            .await
            .unwrap();
    }

    let before_event = storage
        .latest_event_id("r_legacy_unnorm", "c_legacy_unnorm")
        .await
        .unwrap();

    // Must promote the unnormalized legacy room AND revive the soft-deleted human without
    // hitting `members_human` unique constraint violation.
    let promoted = storage
        .ensure_default_direct_room(&chats_dir)
        .await
        .unwrap();
    assert_eq!(promoted.id, "r_legacy_unnorm");
    assert_eq!(promoted.room_kind, RoomKind::Direct);
    assert!(promoted.repository_key.is_none());

    let members = storage
        .list_members("r_legacy_unnorm", "c_legacy_unnorm", false)
        .await
        .unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].id, "m_human_soft_del");
    assert_eq!(members[0].kind, MemberKind::Human);
    assert_eq!(members[0].presence, Presence::Available);
    assert!(members[0].deleted_at.is_none());

    let events = storage
        .list_room_events_after("r_legacy_unnorm", "c_legacy_unnorm", before_event, 50)
        .await
        .unwrap();
    assert!(events
        .iter()
        .any(|e| e.kind == "member" && e.entity_id == "m_human_soft_del"));

    // Rerun is strictly idempotent.
    let again = storage
        .ensure_default_direct_room(&chats_dir)
        .await
        .unwrap();
    assert_eq!(again.id, "r_legacy_unnorm");
    storage.pool().close().await;
}
