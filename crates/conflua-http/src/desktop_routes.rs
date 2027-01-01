//! Pure Rust desktop host helper functions (offline notifications and git worktree resolution).
//!
//! All legacy `/local/desktop/*` HTTP/SSE routes have been migrated to Tauri 2 native IPC
//! commands and native events (Flow 2.2).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use conflua_desktop_host::{
    native_message, ResolvedLanguage, EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS,
};
use conflua_domain::models::{Channel, Delivery, DeliveryStatus, MemberKind, Message, Presence};
use conflua_domain::tsid::new_tsid;
use conflua_storage::{MessageFilter, MessageSearchFilter, PublishOutcome, Storage};
use conflua_workspace::{
    build_workspace_roots, resolve_workspace_root, WorkspaceChannelRef, WorkspaceFilesService,
};
use sha2::{Digest, Sha256};

use crate::ports::RuntimeAdapterPort;

/// Resolve a `worktree:<12hex>` workspace root ID under `workspace_path` while accounting for
/// active channel working directories.
pub fn resolve_git_worktree_path_with_channels(
    workspace_path: &str,
    channels: &[Channel],
    worktree_root_id: &str,
) -> Option<PathBuf> {
    let service = WorkspaceFilesService::default();
    let discovered = service.discover_git_worktrees(workspace_path);
    let channel_refs: Vec<WorkspaceChannelRef> = channels
        .iter()
        .map(|ch| WorkspaceChannelRef {
            id: ch.id.clone(),
            name: ch.name.clone(),
            status: ch.status.as_str().to_string(),
            working_path: ch.working_path.clone(),
            branch: ch.branch.clone(),
        })
        .collect();
    let roots = build_workspace_roots(workspace_path, &channel_refs, &discovered);
    resolve_workspace_root(&roots, worktree_root_id)
        .ok()
        .map(|root| PathBuf::from(&root.path))
}

/// Publish offline notices to active channels that had human messages since `started_at`
/// and currently have busy Agent members, wake the dispatcher, wait up to 5 seconds for
/// pending deliveries to be claimed, and discard/soft-delete any unclaimed pending deliveries.
pub async fn notify_desktop_offline(
    storage: &Storage,
    runtime_adapter: &dyn RuntimeAdapterPort,
    started_at: std::time::SystemTime,
    run_id: &str,
    language: ResolvedLanguage,
    stop_requested: Option<&(dyn Fn() -> bool + Send + Sync)>,
) -> usize {
    let started_at_utc: DateTime<Utc> = DateTime::<Utc>::from(started_at);
    let Ok(rooms) = storage.list_rooms().await else {
        return 0;
    };
    let content = native_message(language, "offline").to_string();
    let mut published: Vec<(String, String, String)> = Vec::new();

    for room in rooms {
        let Ok(channels) = storage.list_channels(&room.id, Some("active")).await else {
            continue;
        };
        for ch in channels {
            let Ok(members) = storage.list_members(&room.id, &ch.id, false).await else {
                continue;
            };
            let human_members: Vec<_> = members
                .iter()
                .filter(|m| m.kind == MemberKind::Human && m.deleted_at.is_none())
                .collect();
            let busy_agents: Vec<_> = members
                .iter()
                .filter(|m| {
                    m.kind == MemberKind::Agent
                        && m.deleted_at.is_none()
                        && m.presence == Presence::Busy
                })
                .collect();
            if human_members.is_empty() || busy_agents.is_empty() {
                continue;
            }
            let human_ids: Vec<String> = human_members.iter().map(|m| m.id.clone()).collect();
            let filter = MessageFilter {
                search_filter: Some(MessageSearchFilter {
                    sender_ids: human_ids,
                    created_after: Some(started_at_utc),
                    ..MessageSearchFilter::default()
                }),
                limit: 1,
                ..MessageFilter::default()
            };
            let recent = match storage
                .select_message_window(&room.id, &ch.id, &filter)
                .await
            {
                Ok(msgs) => msgs,
                Err(_) => continue,
            };
            if recent.is_empty() {
                continue;
            }

            let sender = human_members[0];
            let scope = format!("{}:{}", room.id, ch.id);
            let room_key = &hex::encode(Sha256::digest(scope.as_bytes()))[..12];
            let pub_id = format!("desktop-offline-{run_id}-{room_key}");
            let now = Utc::now();
            let mentioned_member_ids: Vec<String> =
                busy_agents.iter().map(|m| m.id.clone()).collect();
            let recipient_ids = mentioned_member_ids.clone();
            let deliveries: Vec<Delivery> = busy_agents
                .iter()
                .filter_map(|target| {
                    let sess_id = target.session_id.as_ref()?;
                    Some(Delivery {
                        id: new_tsid(),
                        target_member_id: target.id.clone(),
                        target_session_id: sess_id.clone(),
                        client_message_id: format!("offline-{}", new_tsid()),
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
                    })
                })
                .collect();

            let mut message = Message {
                id: new_tsid(),
                publication_id: Some(pub_id),
                seq: 0,
                sender_id: sender.id.clone(),
                sender_name: sender.name.clone(),
                sender_channel_id: None,
                sender_channel_name: None,
                content: content.clone(),
                capabilities: Vec::new(),
                mentioned_member_ids,
                mentioned_group_ids: Vec::new(),
                group_mentions: Vec::new(),
                recipient_ids,
                reply_to_message_id: None,
                created_at: now,
                deliveries,
                message_kind: conflua_domain::models::MessageKind::Chat,
                direct_meta: None,
            };

            match storage
                .publish_message_active_atomic(&room.id, &ch.id, &mut message)
                .await
            {
                Ok(PublishOutcome::Created(msg)) | Ok(PublishOutcome::Existing(msg)) => {
                    published.push((room.id.clone(), ch.id.clone(), msg.id));
                }
                Err(err) => {
                    tracing::warn!(
                        room_id = %room.id,
                        channel_id = %ch.id,
                        error = %err,
                        "unable to publish desktop offline notification"
                    );
                }
            }
        }
    }

    if published.is_empty() {
        return 0;
    }

    runtime_adapter.wake_dispatcher();

    let deadline =
        Instant::now() + Duration::from_secs(EXIT_NOTIFICATION_SUBMISSION_TIMEOUT_SECONDS);
    while Instant::now() < deadline {
        if stop_requested.is_some_and(|f| f()) {
            break;
        }
        let mut any_pending = false;
        for (room_id, channel_id, message_id) in &published {
            if let Ok(Some(msg)) = storage.find_message(room_id, channel_id, message_id).await {
                if msg
                    .deliveries
                    .iter()
                    .any(|d| d.status == DeliveryStatus::Pending && d.deleted_at.is_none())
                {
                    any_pending = true;
                    break;
                }
            }
        }
        if !any_pending {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // Discard any still-pending deliveries and soft-delete orphaned notifications.
    let now = Utc::now();
    for (room_id, channel_id, message_id) in &published {
        if let Ok(Some(msg)) = storage.find_message(room_id, channel_id, message_id).await {
            let has_pending = msg
                .deliveries
                .iter()
                .any(|d| d.status == DeliveryStatus::Pending && d.deleted_at.is_none());
            if has_pending {
                let _ = storage
                    .cancel_unfinished_deliveries_for_message(room_id, channel_id, message_id, now)
                    .await;
                if let Ok(Some(after)) = storage.find_message(room_id, channel_id, message_id).await
                {
                    let has_any_remaining = after.deliveries.iter().any(|d| d.deleted_at.is_none());
                    if !has_any_remaining {
                        let _ = storage
                            .delete_message_atomic(room_id, channel_id, message_id, now)
                            .await;
                    }
                }
            }
        }
    }

    published.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_domain::models::{ChannelStatus, Member, Room, Session, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool};
    use tempfile::tempdir;

    #[tokio::test]
    async fn notify_desktop_offline_publishes_to_busy_agent_channels_with_recent_human_msg() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("offline.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));

        let started_at = std::time::SystemTime::now() - Duration::from_secs(60);
        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "R1".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: None,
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
                name: "main".into(),
                description: String::new(),
                working_path: String::new(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: None,
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "m_human".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "User".into(),
                    initials: "U".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "human".into(),
                    observed_at: None,
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess1".into(),
                    name: "Bot".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Busy,
                    observed_at: None,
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
                    id: "m_agent".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess1".into()),
                    group_id: None,
                    name: "Bot".into(),
                    initials: "B".into(),
                    presence: Presence::Busy,
                    activity: "working".into(),
                    activity_source: "codex".into(),
                    observed_at: None,
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let mut msg = Message {
            id: new_tsid(),
            publication_id: Some("pub-human-1".into()),
            seq: 0,
            sender_id: "m_human".into(),
            sender_name: "User".into(),
            sender_channel_id: None,
            sender_channel_name: None,
            content: "hello".into(),
            capabilities: Vec::new(),
            mentioned_member_ids: vec!["m_agent".into()],
            mentioned_group_ids: Vec::new(),
            group_mentions: Vec::new(),
            recipient_ids: vec!["m_agent".into()],
            reply_to_message_id: None,
            created_at: Utc::now(),
            deliveries: Vec::new(),
            message_kind: conflua_domain::models::MessageKind::Chat,
            direct_meta: None,
        };
        storage
            .publish_message_active_atomic("r1", "c1", &mut msg)
            .await
            .unwrap();

        let stop = || true;
        let count = notify_desktop_offline(
            &storage,
            &crate::ports::NoopRuntimeAdapterPort,
            started_at,
            "run1",
            ResolvedLanguage::En,
            Some(&stop),
        )
        .await;
        assert_eq!(count, 1);

        storage.pool().close().await;
    }
}
