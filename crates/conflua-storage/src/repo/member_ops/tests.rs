use super::helpers::collect_ordered_room_and_channel_locks;
use super::*;
use crate::pool::DbPool;
use crate::repo::Storage;
use crate::{migrate_sqlite, open_sqlite_pool};
use chrono::Utc;
use conflua_domain::models::{Channel, ChannelStatus, Room, Session, WorkspaceKind};
use conflua_domain::models::{HostingMode, Member, MemberGroup, MemberKind, Presence};
use tempfile::tempdir;

async fn setup_storage() -> (tempfile::TempDir, Storage) {
    let dir = tempdir().unwrap();
    let db = dir.path().join("member_ops.db");
    let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
    migrate_sqlite(&pool).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    let now = Utc::now();

    storage
        .insert_room(&Room {
            id: "r1".into(),
            name: "room1".into(),
            workspace_path: "/tmp/ws1".into(),
            raw_workspace_path: "/tmp/ws1".into(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    for (cid, name, status, kind, wp) in [
        (
            "c1",
            "default",
            ChannelStatus::Active,
            WorkspaceKind::Existing,
            "/tmp/ws1",
        ),
        (
            "c2",
            "dev",
            ChannelStatus::Active,
            WorkspaceKind::Existing,
            "/tmp/ws1",
        ),
        (
            "c3",
            "archived",
            ChannelStatus::Archived,
            WorkspaceKind::Existing,
            "/tmp/ws1",
        ),
        (
            "c4",
            "wt",
            ChannelStatus::Active,
            WorkspaceKind::Worktree,
            "/tmp/ws1-wt",
        ),
    ] {
        storage
            .insert_channel(&Channel {
                id: cid.into(),
                room_id: "r1".into(),
                name: name.into(),
                description: String::new(),
                working_path: wp.into(),
                is_default: cid == "c1",
                status,
                workspace_kind: kind,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: (status == ChannelStatus::Archived).then_some(now),
            })
            .await
            .unwrap();
    }
    (dir, storage)
}

#[test]
fn normalizes_workspace_identities_consistently() {
    assert_eq!(
        normalize_workspace_identity("/tmp/a/b/../c/"),
        normalize_workspace_identity("/tmp/a/c")
    );
    assert_eq!(
        normalize_workspace_identity("C:\\Work\\Repo\\"),
        normalize_workspace_identity("c:/work/repo")
    );
}

#[tokio::test]
async fn migrate_member_atomic_enforces_invariants_and_moves_member() {
    let (_dir, storage) = setup_storage().await;
    let now = Utc::now();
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
        .insert_member(
            "r1",
            "c1",
            &Member {
                id: "m1".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-1".into()),
                group_id: Some("g1".into()),
                name: "Alice".into(),
                initials: "AL".into(),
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

    // Reject archived target channel
    let err = storage
        .migrate_member_atomic("r1", "c1", "c3", "m1", "m-new", None, now)
        .await
        .unwrap_err();
    assert_eq!(err.code, "channel_archived");

    // Reject different working_path (worktree channel)
    let err = storage
        .migrate_member_atomic("r1", "c1", "c4", "m1", "m-new", None, now)
        .await
        .unwrap_err();
    assert_eq!(err.code, "channel_directory_mismatch");

    // Valid migration c1 -> c2 clears group_id, preserves session_id, retires m1
    let res = storage
        .migrate_member_atomic("r1", "c1", "c2", "m1", "m2", Some("AliceMoved"), now)
        .await
        .unwrap();
    assert_eq!(res.migrated.id, "m2");
    assert_eq!(res.migrated.name, "AliceMoved");
    assert_eq!(res.migrated.group_id, None);
    assert_eq!(res.migrated.session_id.as_deref(), Some("sess-1"));
    assert!(storage
        .find_member("r1", "c1", "m1")
        .await
        .unwrap()
        .is_none());
    assert!(storage
        .find_member("r1", "c2", "m2")
        .await
        .unwrap()
        .is_some());
    assert_eq!(
        storage
            .count_active_session_bindings("sess-1")
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn delete_group_subtree_and_active_session_bindings() {
    let (_dir, storage) = setup_storage().await;
    let now = Utc::now();
    storage
        .upsert_session(
            "r1",
            &Session {
                id: "sess-shared".into(),
                name: "shared".into(),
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
        .insert_member_group(&MemberGroup {
            id: "g-root".into(),
            room_id: "r1".into(),
            channel_id: "c1".into(),
            name: "Root".into(),
            parent_group_id: None,
            deleted_at: None,
        })
        .await
        .unwrap();
    storage
        .insert_member_group(&MemberGroup {
            id: "g-child".into(),
            room_id: "r1".into(),
            channel_id: "c1".into(),
            name: "Child".into(),
            parent_group_id: Some("g-root".into()),
            deleted_at: None,
        })
        .await
        .unwrap();
    storage
        .insert_member(
            "r1",
            "c1",
            &Member {
                id: "m-in-child".into(),
                kind: MemberKind::Agent,
                session_id: Some("sess-shared".into()),
                group_id: Some("g-child".into()),
                name: "Worker1".into(),
                initials: "WO".into(),
                presence: Presence::Available,
                activity: "idle".into(),
                activity_source: "antigravity".into(),
                observed_at: Some(now),
                deleted_at: None,
                hosting_mode: HostingMode::Managed,
                last_external_seen_at: None,
            },
        )
        .await
        .unwrap();
    // Also bind sess-shared in c2 (active) and c3 (archived - must NOT count!)
    for (cid, mid) in [("c2", "m-c2"), ("c3", "m-c3")] {
        storage
            .insert_member(
                "r1",
                cid,
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-shared".into()),
                    group_id: None,
                    name: mid.into(),
                    initials: "MC".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "antigravity".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }

    // Only c1 + c2 count (c3 is archived)
    assert_eq!(
        storage
            .count_active_session_bindings("sess-shared")
            .await
            .unwrap(),
        2
    );

    // Refuses non-empty group without confirm_contents
    let err = storage
        .delete_member_group_subtree_atomic("r1", "c1", "g-root", false, now)
        .await
        .unwrap_err();
    assert_eq!(err.code, "member_group_not_empty");

    // Cascades with confirm_contents = true
    let deleted = storage
        .delete_member_group_subtree_atomic("r1", "c1", "g-root", true, now)
        .await
        .unwrap();
    assert_eq!(deleted.deleted_group_ids.len(), 2);
    assert_eq!(deleted.removed_members.len(), 1);
    assert_eq!(deleted.removed_members[0].id, "m-in-child");
    assert!(storage
        .list_member_groups("r1", "c1")
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        storage
            .count_active_session_bindings("sess-shared")
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn global_session_lookup_offline_and_atomic_presence_sync() {
    let (_dir, storage) = setup_storage().await;
    let now = Utc::now();
    storage
        .upsert_session(
            "r1",
            &Session {
                id: "sess-sync".into(),
                name: "sync-title".into(),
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
    for (cid, mid, name) in [("c1", "m-c1", "BotA"), ("c2", "m-c2", "BotB")] {
        storage
            .insert_member(
                "r1",
                cid,
                &Member {
                    id: mid.into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-sync".into()),
                    group_id: None,
                    name: name.into(),
                    initials: "BO".into(),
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
    }

    let found = storage
        .find_session_globally("SESS-SYNC")
        .await
        .unwrap()
        .expect("session must be found globally");
    assert_eq!(found.room_id, "r1");
    assert_eq!(found.workspace_path, "/tmp/ws1");
    assert_eq!(found.session.runtime, "codex");

    // Atomic presence sync updates session + all active bound members + room events
    let refreshed = storage
        .update_member_and_session_presence_atomic(
            "r1",
            "c1",
            "m-c1",
            "sess-sync",
            Presence::Offline,
            "共享 Codex 会话离线",
            "codex",
            None,
            None,
            None,
            now,
        )
        .await
        .unwrap();
    assert_eq!(refreshed.presence, Presence::Offline);
    let peer = storage
        .find_member("r1", "c2", "m-c2")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(peer.presence, Presence::Offline);
    let sess = storage
        .find_session("r1", "sess-sync")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sess.presence, Presence::Offline);
    assert!(!storage
        .list_room_events_after("r1", "c1", 0, 20)
        .await
        .unwrap()
        .is_empty());
    assert!(!storage
        .list_room_events_after("r1", "c2", 0, 20)
        .await
        .unwrap()
        .is_empty());

    // Resume back to available, then mark offline globally
    let resumed = storage
        .update_member_and_session_presence_atomic(
            "r1",
            "c1",
            "m-c1",
            "sess-sync",
            Presence::Available,
            "共享 Codex 会话空闲",
            "codex",
            Some("renamed-on-resume"),
            None,
            Some("xhigh"),
            now,
        )
        .await
        .unwrap();
    assert_eq!(resumed.presence, Presence::Available);
    storage
        .mark_session_offline_globally("sess-sync", now)
        .await
        .unwrap();
    let sess_after = storage
        .find_session("r1", "sess-sync")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sess_after.presence, Presence::Offline);
    assert_eq!(sess_after.name, "renamed-on-resume");
    assert_eq!(sess_after.reasoning_effort.as_deref(), Some("xhigh"));

    // find_session_model_and_effort_globally returns persisted (runtime, model, effort)
    let meta = storage
        .find_session_model_and_effort_globally("SESS-SYNC")
        .await
        .unwrap()
        .expect("global model/effort lookup");
    assert_eq!(meta.0, "codex");
    assert_eq!(meta.1.as_deref(), Some("gpt-5.4"));
    assert_eq!(meta.2.as_deref(), Some("xhigh"));

    // upsert_session with reasoning_effort: None preserves existing effort (COALESCE)
    let mut without_effort = sess_after.clone();
    without_effort.reasoning_effort = None;
    storage.upsert_session("r1", &without_effort).await.unwrap();
    assert_eq!(
        storage
            .find_session("r1", "sess-sync")
            .await
            .unwrap()
            .unwrap()
            .reasoning_effort
            .as_deref(),
        Some("xhigh")
    );

    // update_session_model_atomic preserves effort when None, updates when Some(Some), clears when Some(None)
    let changed = storage
        .update_session_model_atomic("r1", "sess-sync", Some("gpt-5.4-mini"), None, now)
        .await
        .unwrap();
    assert!(changed);
    let after_model_only = storage
        .find_session("r1", "sess-sync")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_model_only.model.as_deref(), Some("gpt-5.4-mini"));
    assert_eq!(after_model_only.reasoning_effort.as_deref(), Some("xhigh"));

    let changed_effort = storage
        .update_session_model_atomic("r1", "sess-sync", None, Some(Some("low")), now)
        .await
        .unwrap();
    assert!(changed_effort);
    let after_effort_only = storage
        .find_session("r1", "sess-sync")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_effort_only.model.as_deref(), Some("gpt-5.4-mini"));
    assert_eq!(after_effort_only.reasoning_effort.as_deref(), Some("low"));

    let cleared_effort = storage
        .update_session_model_atomic("r1", "sess-sync", Some("non-reasoning"), Some(None), now)
        .await
        .unwrap();
    assert!(cleared_effort);
    let after_clear = storage
        .find_session("r1", "sess-sync")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after_clear.model.as_deref(), Some("non-reasoning"));
    assert_eq!(after_clear.reasoning_effort, None);
}

#[test]
fn ordered_room_and_channel_lock_targets_dedup_and_sort_ascending() {
    let (rooms, channels) = collect_ordered_room_and_channel_locks(
        vec!["r3".into(), "r1".into(), "r3".into()],
        vec![
            ("r2".into(), "c2".into()),
            ("r1".into(), "c9".into()),
            ("r1".into(), "c1".into()),
            ("r2".into(), "c2".into()),
            ("r1".into(), "c1".into()),
        ],
    );
    assert_eq!(rooms, vec!["r1", "r2", "r3"]);
    assert_eq!(
        channels,
        vec![
            ("r1".to_string(), "c1".to_string()),
            ("r1".to_string(), "c9".to_string()),
            ("r2".to_string(), "c2".to_string()),
        ]
    );
}

#[tokio::test]
async fn list_active_bound_sessions_filters_active_agents_with_runtime() {
    let (_dir, storage) = setup_storage().await;
    let now = Utc::now();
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
    for (cid, mid, kind, sid, name, presence, activity) in [
        (
            "c1",
            "u1",
            MemberKind::Human,
            None,
            "User",
            Presence::Available,
            "online",
        ),
        (
            "c1",
            "m-unbound",
            MemberKind::Agent,
            None,
            "Unbound",
            Presence::Unknown,
            "未绑定",
        ),
        (
            "c1",
            "m-agy",
            MemberKind::Agent,
            Some("sess-agy".to_string()),
            "AgyBot",
            Presence::Busy,
            "Antigravity 会话忙碌",
        ),
        (
            "c3",
            "m-arch",
            MemberKind::Agent,
            Some("sess-agy".to_string()),
            "ArchBot",
            Presence::Available,
            "idle",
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
                    presence,
                    activity: activity.into(),
                    activity_source: "antigravity".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
    }
    let rows = storage.list_active_bound_sessions().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].room_id, "r1");
    assert_eq!(rows[0].channel_id, "c1");
    assert_eq!(rows[0].member_id, "m-agy");
    assert_eq!(rows[0].session_id, "sess-agy");
    assert_eq!(rows[0].runtime, "antigravity");
    assert_eq!(rows[0].current_presence, Presence::Busy);
    assert_eq!(rows[0].current_activity, "Antigravity 会话忙碌");
    assert_eq!(rows[0].hosting_mode, HostingMode::Managed);

    // Toggle hosting_mode to external and touch last_external_seen_at
    let updated = storage
        .update_member_hosting_mode_atomic(
            "r1",
            "c1",
            "m-agy",
            HostingMode::External,
            Some("外部会话待拉取"),
            now,
        )
        .await
        .unwrap();
    assert_eq!(updated.hosting_mode, HostingMode::External);
    assert_eq!(updated.activity, "外部会话待拉取");

    let seen_at = chrono::DateTime::from_timestamp_micros(
        (now + chrono::Duration::seconds(42)).timestamp_micros(),
    )
    .unwrap();
    assert!(storage
        .touch_member_external_seen("r1", "c1", "m-agy", seen_at)
        .await
        .unwrap());
    let fetched = storage
        .find_member("r1", "c1", "m-agy")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched.hosting_mode, HostingMode::External);
    assert_eq!(fetched.last_external_seen_at, Some(seen_at));

    let rows_after = storage.list_active_bound_sessions().await.unwrap();
    assert_eq!(rows_after[0].hosting_mode, HostingMode::External);

    // Human members cannot switch hosting mode
    let human_err = storage
        .update_member_hosting_mode_atomic("r1", "c1", "u1", HostingMode::External, None, now)
        .await
        .unwrap_err();
    assert_eq!(human_err.code, "human_member_edit_forbidden");
}
