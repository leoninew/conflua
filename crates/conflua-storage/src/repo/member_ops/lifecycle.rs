use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Member, MemberGroup, MemberKind};
use sqlx::Row;

use super::helpers::{
    group_from_pg, group_from_sqlite, member_from_pg, member_from_sqlite, validate_member_tree,
    validate_migration_target, walk_group_subtree_ordered,
};
use super::{DeletedGroupSubtree, MigratedMemberResult};
use crate::pool::DbPool;
use crate::repo::locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_channels_pg, lock_room_pg,
};
use crate::repo::{format_ts, map_sqlx_error, Storage};

impl Storage {
    /// Atomically migrate an active agent member from `source_channel_id` to `target_channel_id`
    /// within the same room and matching working directory.
    ///
    /// Soft-deletes the source member, inserts a fresh member in `target_channel_id` with
    /// `group_id = None` preserving its bound session (without closing the session), and appends
    /// room events for both channels.
    #[allow(clippy::too_many_arguments)]
    pub async fn migrate_member_atomic(
        &self,
        room_id: &str,
        source_channel_id: &str,
        target_channel_id: &str,
        member_id: &str,
        new_member_id: &str,
        requested_name: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<MigratedMemberResult, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let now_str = format_ts(now);

                let room_ws: String = sqlx::query_scalar(
                    "SELECT workspace_path FROM rooms WHERE id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("room_not_found", "聊天室不存在"))?;

                let src_ch = sqlx::query(
                    "SELECT status, worktree_path FROM channels
                     WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(source_channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;
                let src_status: String = src_ch.get("status");
                let src_worktree: Option<String> = src_ch.get("worktree_path");
                let src_working_path = src_worktree
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| room_ws.clone());

                let dst_ch = sqlx::query(
                    "SELECT status, worktree_path FROM channels
                     WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(target_channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;
                let dst_status: String = dst_ch.get("status");
                let dst_worktree: Option<String> = dst_ch.get("worktree_path");
                let dst_working_path = dst_worktree.filter(|s| !s.is_empty()).unwrap_or(room_ws);

                let src_row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(source_channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let source_member = member_from_sqlite(&src_row);

                let dst_rows = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(target_channel_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let target_members: Vec<Member> = dst_rows.iter().map(member_from_sqlite).collect();

                let next_name = requested_name.unwrap_or(&source_member.name);
                validate_migration_target(
                    &src_status,
                    &dst_status,
                    &src_working_path,
                    &dst_working_path,
                    &source_member,
                    &target_members,
                    next_name,
                )?;

                let retired = sqlx::query(
                    "UPDATE members SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&now_str)
                .bind(&now_str)
                .bind(room_id)
                .bind(source_channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if retired != 1 {
                    return Err(DomainError::not_found("member_not_found", "成员不存在"));
                }

                let initials: String = next_name.chars().take(2).collect::<String>().to_uppercase();
                let observed_at = source_member.observed_at.unwrap_or(now);
                let migrated = Member {
                    id: new_member_id.to_string(),
                    kind: MemberKind::Agent,
                    session_id: source_member.session_id.clone(),
                    group_id: None,
                    name: next_name.to_string(),
                    initials,
                    presence: source_member.presence,
                    activity: source_member.activity.clone(),
                    activity_source: source_member.activity_source.clone(),
                    observed_at: Some(observed_at),
                    deleted_at: None,
                    hosting_mode: source_member.hosting_mode,
                    last_external_seen_at: source_member.last_external_seen_at,
                };
                migrated.validate()?;

                sqlx::query(
                    "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, NULL, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&migrated.id)
                .bind(room_id)
                .bind(target_channel_id)
                .bind(&migrated.session_id)
                .bind(&migrated.name)
                .bind(migrated.kind.as_str())
                .bind(&migrated.initials)
                .bind(migrated.presence.as_str())
                .bind(&migrated.activity)
                .bind(&migrated.activity_source)
                .bind(format_ts(observed_at))
                .bind(migrated.hosting_mode.as_str())
                .bind(migrated.last_external_seen_at.map(format_ts))
                .bind(&now_str)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                for (ch_id, entity_id) in [
                    (source_channel_id, member_id),
                    (target_channel_id, migrated.id.as_str()),
                ] {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'member', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(ch_id)
                    .bind(entity_id)
                    .bind(&now_str)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                let mut notified_channels: Vec<String> =
                    vec![source_channel_id.to_string(), target_channel_id.to_string()];
                if let Some(ref sid) = migrated.session_id {
                    let other_rows = sqlx::query(
                        "SELECT DISTINCT m.channel_id, m.session_id
                         FROM members m
                         INNER JOIN channels c
                           ON c.room_id = m.room_id AND c.id = m.channel_id
                          AND c.is_deleted = 0 AND c.status = 'active'
                         WHERE m.room_id = ?
                           AND m.kind = 'agent'
                           AND m.is_deleted = 0
                           AND m.session_id IS NOT NULL
                           AND LOWER(m.session_id) = LOWER(?)
                           AND m.channel_id != ?
                           AND m.channel_id != ?
                         ORDER BY m.channel_id ASC, m.session_id ASC",
                    )
                    .bind(room_id)
                    .bind(sid)
                    .bind(source_channel_id)
                    .bind(target_channel_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    for row in other_rows {
                        let ch_id: String = row.get("channel_id");
                        let bound_sid: String = row.get("session_id");
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES (?, ?, 'session', ?, NULL, ?)",
                        )
                        .bind(room_id)
                        .bind(&ch_id)
                        .bind(&bound_sid)
                        .bind(&now_str)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        notified_channels.push(ch_id);
                    }
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(notified_channels.iter().map(String::as_str));
                Ok(MigratedMemberResult {
                    migrated,
                    retired_member_id: member_id.to_string(),
                    source_channel_id: source_channel_id.to_string(),
                    target_channel_id: target_channel_id.to_string(),
                })
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_room_channels_pg(&mut tx, room_id).await?;

                let room_ws: String = sqlx::query_scalar(
                    "SELECT workspace_path FROM rooms WHERE id = $1 AND NOT is_deleted",
                )
                .bind(room_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("room_not_found", "聊天室不存在"))?;

                let src_ch = sqlx::query(
                    "SELECT status, worktree_path FROM channels
                     WHERE room_id = $1 AND id = $2 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(source_channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;
                let src_status: String = src_ch.get("status");
                let src_worktree: Option<String> = src_ch.get("worktree_path");
                let src_working_path = src_worktree
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| room_ws.clone());

                let dst_ch = sqlx::query(
                    "SELECT status, worktree_path FROM channels
                     WHERE room_id = $1 AND id = $2 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(target_channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;
                let dst_status: String = dst_ch.get("status");
                let dst_worktree: Option<String> = dst_ch.get("worktree_path");
                let dst_working_path = dst_worktree.filter(|s| !s.is_empty()).unwrap_or(room_ws);

                let src_row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(source_channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let source_member = member_from_pg(&src_row);

                let dst_rows = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(target_channel_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let target_members: Vec<Member> = dst_rows.iter().map(member_from_pg).collect();

                let next_name = requested_name.unwrap_or(&source_member.name);
                validate_migration_target(
                    &src_status,
                    &dst_status,
                    &src_working_path,
                    &dst_working_path,
                    &source_member,
                    &target_members,
                    next_name,
                )?;

                let retired = sqlx::query(
                    "UPDATE members SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(now)
                .bind(room_id)
                .bind(source_channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if retired != 1 {
                    return Err(DomainError::not_found("member_not_found", "成员不存在"));
                }

                let initials: String = next_name.chars().take(2).collect::<String>().to_uppercase();
                let observed_at = source_member.observed_at.unwrap_or(now);
                let migrated = Member {
                    id: new_member_id.to_string(),
                    kind: MemberKind::Agent,
                    session_id: source_member.session_id.clone(),
                    group_id: None,
                    name: next_name.to_string(),
                    initials,
                    presence: source_member.presence,
                    activity: source_member.activity.clone(),
                    activity_source: source_member.activity_source.clone(),
                    observed_at: Some(observed_at),
                    deleted_at: None,
                    hosting_mode: source_member.hosting_mode,
                    last_external_seen_at: source_member.last_external_seen_at,
                };
                migrated.validate()?;

                sqlx::query(
                    "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, NULL, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, false)",
                )
                .bind(&migrated.id)
                .bind(room_id)
                .bind(target_channel_id)
                .bind(&migrated.session_id)
                .bind(&migrated.name)
                .bind(migrated.kind.as_str())
                .bind(&migrated.initials)
                .bind(migrated.presence.as_str())
                .bind(&migrated.activity)
                .bind(&migrated.activity_source)
                .bind(observed_at)
                .bind(migrated.hosting_mode.as_str())
                .bind(migrated.last_external_seen_at)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                for (ch_id, entity_id) in [
                    (source_channel_id, member_id),
                    (target_channel_id, migrated.id.as_str()),
                ] {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'member', $3, NULL, $4)",
                    )
                    .bind(room_id)
                    .bind(ch_id)
                    .bind(entity_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                let mut notified_channels: Vec<String> =
                    vec![source_channel_id.to_string(), target_channel_id.to_string()];
                if let Some(ref sid) = migrated.session_id {
                    let other_rows = sqlx::query(
                        "SELECT DISTINCT m.channel_id, m.session_id
                         FROM members m
                         INNER JOIN channels c
                           ON c.room_id = m.room_id AND c.id = m.channel_id
                          AND NOT c.is_deleted AND c.status = 'active'
                         WHERE m.room_id = $1
                           AND m.kind = 'agent'
                           AND NOT m.is_deleted
                           AND m.session_id IS NOT NULL
                           AND LOWER(m.session_id) = LOWER($2)
                           AND m.channel_id != $3
                           AND m.channel_id != $4
                         ORDER BY m.channel_id ASC, m.session_id ASC",
                    )
                    .bind(room_id)
                    .bind(sid)
                    .bind(source_channel_id)
                    .bind(target_channel_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    for row in other_rows {
                        let ch_id: String = row.get("channel_id");
                        let bound_sid: String = row.get("session_id");
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'session', $3, NULL, $4)",
                        )
                        .bind(room_id)
                        .bind(&ch_id)
                        .bind(&bound_sid)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        notified_channels.push(ch_id);
                    }
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(notified_channels.iter().map(String::as_str));
                Ok(MigratedMemberResult {
                    migrated,
                    retired_member_id: member_id.to_string(),
                    source_channel_id: source_channel_id.to_string(),
                    target_channel_id: target_channel_id.to_string(),
                })
            }
        }
    }

    /// Atomically inspect a member group subtree, enforce `confirm_contents` when child groups
    /// or members exist, and recursively soft-delete all members and descendant groups.
    pub async fn delete_member_group_subtree_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        group_id: &str,
        confirm_contents: bool,
        deleted_at: DateTime<Utc>,
    ) -> Result<DeletedGroupSubtree, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(deleted_at);

                let ch_status: String = sqlx::query_scalar(
                    "SELECT status FROM channels WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;
                if ch_status != "active" {
                    return Err(DomainError::conflict(
                        "channel_archived",
                        "频道已归档，当前为只读",
                    ));
                }

                let group_rows = sqlx::query(
                    "SELECT id, room_id, channel_id, name, parent_group_id, deleted_at
                     FROM member_groups
                     WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let groups: HashMap<String, MemberGroup> = group_rows
                    .iter()
                    .map(group_from_sqlite)
                    .map(|g| (g.id.clone(), g))
                    .collect();

                if !groups.contains_key(group_id) {
                    return Err(DomainError::not_found(
                        "member_group_not_found",
                        "成员分组不存在",
                    ));
                }

                let member_rows = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let active_members: Vec<Member> =
                    member_rows.iter().map(member_from_sqlite).collect();

                let group_order = walk_group_subtree_ordered(&groups, group_id);
                let subtree_ids: HashSet<&str> = group_order.iter().map(String::as_str).collect();
                let removed_members: Vec<Member> = active_members
                    .iter()
                    .filter(|m| {
                        m.group_id
                            .as_deref()
                            .is_some_and(|gid| subtree_ids.contains(gid))
                    })
                    .cloned()
                    .collect();

                if (group_order.len() > 1 || !removed_members.is_empty()) && !confirm_contents {
                    return Err(DomainError::conflict(
                        "member_group_not_empty",
                        "分组仍有子组或成员，请确认一并删除",
                    ));
                }
                validate_member_tree(&groups, &active_members)?;

                for member in &removed_members {
                    sqlx::query(
                        "UPDATE members SET is_deleted = 1, deleted_at = ?, updated_at = ?
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(&ts)
                    .bind(&ts)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&member.id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'member', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&member.id)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                for gid in group_order.iter().rev() {
                    sqlx::query(
                        "UPDATE member_groups SET is_deleted = 1, deleted_at = ?, updated_at = ?
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(&ts)
                    .bind(&ts)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(gid)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, 'room', ?, NULL, ?)",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(room_id)
                .bind(&ts)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(DeletedGroupSubtree {
                    deleted_group_ids: group_order,
                    removed_members,
                })
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;

                let ch_status: String = sqlx::query_scalar(
                    "SELECT status FROM channels WHERE room_id = $1 AND id = $2 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;
                if ch_status != "active" {
                    return Err(DomainError::conflict(
                        "channel_archived",
                        "频道已归档，当前为只读",
                    ));
                }

                let group_rows = sqlx::query(
                    "SELECT id, room_id, channel_id, name, parent_group_id, deleted_at
                     FROM member_groups
                     WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let groups: HashMap<String, MemberGroup> = group_rows
                    .iter()
                    .map(group_from_pg)
                    .map(|g| (g.id.clone(), g))
                    .collect();

                if !groups.contains_key(group_id) {
                    return Err(DomainError::not_found(
                        "member_group_not_found",
                        "成员分组不存在",
                    ));
                }

                let member_rows = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let active_members: Vec<Member> = member_rows.iter().map(member_from_pg).collect();

                let group_order = walk_group_subtree_ordered(&groups, group_id);
                let subtree_ids: HashSet<&str> = group_order.iter().map(String::as_str).collect();
                let removed_members: Vec<Member> = active_members
                    .iter()
                    .filter(|m| {
                        m.group_id
                            .as_deref()
                            .is_some_and(|gid| subtree_ids.contains(gid))
                    })
                    .cloned()
                    .collect();

                if (group_order.len() > 1 || !removed_members.is_empty()) && !confirm_contents {
                    return Err(DomainError::conflict(
                        "member_group_not_empty",
                        "分组仍有子组或成员，请确认一并删除",
                    ));
                }
                validate_member_tree(&groups, &active_members)?;

                for member in &removed_members {
                    sqlx::query(
                        "UPDATE members SET is_deleted = true, deleted_at = $1, updated_at = $1
                         WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                    )
                    .bind(deleted_at)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&member.id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'member', $3, NULL, $4)",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&member.id)
                    .bind(deleted_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                for gid in group_order.iter().rev() {
                    sqlx::query(
                        "UPDATE member_groups SET is_deleted = true, deleted_at = $1, updated_at = $1
                         WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                    )
                    .bind(deleted_at)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(gid)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, 'room', $3, NULL, $4)",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(room_id)
                .bind(deleted_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(DeletedGroupSubtree {
                    deleted_group_ids: group_order,
                    removed_members,
                })
            }
        }
    }
}
