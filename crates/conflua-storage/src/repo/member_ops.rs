// Atomic member migration, recursive member group deletion, and session-binding helpers.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    HostingMode, Member, MemberGroup, MemberKind, Presence, Session, WorkspaceKind,
};
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use super::locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_channels_pg, lock_room_channels_pg,
    lock_room_pg,
};
use super::{format_ts, map_sqlx_error, parse_ts, PoolRef, Storage};
use crate::pool::DbPool;

/// Result of atomically migrating a member across two active same-directory channels in a room.
#[derive(Debug, Clone)]
pub struct MigratedMemberResult {
    pub migrated: Member,
    pub retired_member_id: String,
    pub source_channel_id: String,
    pub target_channel_id: String,
}

/// Result of atomically deleting a member group and its descendant subtree.
#[derive(Debug, Clone)]
pub struct DeletedGroupSubtree {
    pub deleted_group_ids: Vec<String>,
    pub removed_members: Vec<Member>,
}

/// Active global session binding across non-deleted rooms and active channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSessionBinding {
    pub room_id: String,
    pub channel_id: String,
    pub member_id: String,
    pub member_name: String,
}

/// Single-SQL projection of an active agent session's membership in an active channel
/// within a room, ordered by channel display order (default first, then created_at ASC, id ASC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomAgentChannelBinding {
    pub session_id: String,
    pub channel_id: String,
    pub channel_name: String,
    pub is_default: bool,
    pub workspace_kind: WorkspaceKind,
}

/// Active bound agent member joined with its session runtime across non-deleted rooms
/// and active channels (single-query projection avoiding N+1 lookups).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBoundSessionRow {
    pub room_id: String,
    pub channel_id: String,
    pub member_id: String,
    pub session_id: String,
    pub runtime: String,
    pub current_presence: Presence,
    pub current_activity: String,
    pub hosting_mode: HostingMode,
}

/// Session record joined with its owning non-deleted room's workspace path.
#[derive(Debug, Clone)]
pub struct GlobalSessionRecord {
    pub room_id: String,
    pub workspace_path: String,
    pub session: Session,
}

/// Collect unique, ascending-sorted room IDs and `(room_id, channel_id)` targets so PostgreSQL
/// multi-channel transactions always acquire Level 1 (`rooms`) locks in ascending `room_id` order
/// followed by Level 2 (`channels`) locks in ascending `(room_id, channel_id)` order.
fn collect_ordered_room_and_channel_locks(
    extra_rooms: impl IntoIterator<Item = String>,
    channel_targets: impl IntoIterator<Item = (String, String)>,
) -> (Vec<String>, Vec<(String, String)>) {
    let mut channels: Vec<(String, String)> = channel_targets.into_iter().collect();
    channels.sort();
    channels.dedup();
    let mut rooms: Vec<String> = extra_rooms.into_iter().collect();
    rooms.extend(channels.iter().map(|(r, _)| r.clone()));
    rooms.sort();
    rooms.dedup();
    (rooms, channels)
}

/// Normalize a workspace/working path into a canonical identity for equality comparison,
/// aligned with Python `normalize_workspace_identity`.
pub fn normalize_workspace_identity(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let bytes = trimmed.as_bytes();
    let is_windows_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';

    let (prefix, rest) = if is_windows_drive {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let after_colon = &trimmed[2..];
        let rest = after_colon.trim_start_matches('/');
        (format!("{drive}:/"), rest)
    } else if let Some(after_root) = trimmed.strip_prefix('/') {
        ("/".to_string(), after_root)
    } else {
        (String::new(), trimmed.as_str())
    };

    let mut stack: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                if !stack.is_empty() && stack.last() != Some(&"..") {
                    stack.pop();
                } else if prefix.is_empty() {
                    stack.push("..");
                }
            }
            other => stack.push(other),
        }
    }

    if is_windows_drive {
        let joined = stack.join("/").to_ascii_lowercase();
        format!("{prefix}{joined}")
    } else if prefix == "/" {
        if stack.is_empty() {
            "/".to_string()
        } else {
            format!("/{}", stack.join("/"))
        }
    } else {
        stack.join("/")
    }
}

fn member_from_sqlite(row: &SqliteRow) -> Member {
    let kind_raw: String = row.get("kind");
    let presence_raw: String = row.get("presence");
    let hosting_raw: String = row.get("hosting_mode");
    Member {
        id: row.get("id"),
        kind: MemberKind::parse(&kind_raw).unwrap_or(MemberKind::Agent),
        session_id: row.get("session_id"),
        group_id: row.get("group_id"),
        name: row.get("name"),
        initials: row.get("initials"),
        presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
        activity: row.get("activity"),
        activity_source: row.get("activity_source"),
        observed_at: row
            .get::<Option<String>, _>("observed_at")
            .map(|s| parse_ts(&s)),
        deleted_at: row
            .get::<Option<String>, _>("deleted_at")
            .map(|s| parse_ts(&s)),
        hosting_mode: HostingMode::parse(&hosting_raw).unwrap_or(HostingMode::Managed),
        last_external_seen_at: row
            .get::<Option<String>, _>("last_external_seen_at")
            .map(|s| parse_ts(&s)),
    }
}

fn member_from_pg(row: &PgRow) -> Member {
    let kind_raw: String = row.get("kind");
    let presence_raw: String = row.get("presence");
    let hosting_raw: String = row.get("hosting_mode");
    Member {
        id: row.get("id"),
        kind: MemberKind::parse(&kind_raw).unwrap_or(MemberKind::Agent),
        session_id: row.get("session_id"),
        group_id: row.get("group_id"),
        name: row.get("name"),
        initials: row.get("initials"),
        presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
        activity: row.get("activity"),
        activity_source: row.get("activity_source"),
        observed_at: row.get("observed_at"),
        deleted_at: row.get("deleted_at"),
        hosting_mode: HostingMode::parse(&hosting_raw).unwrap_or(HostingMode::Managed),
        last_external_seen_at: row.get("last_external_seen_at"),
    }
}

fn group_from_sqlite(row: &SqliteRow) -> MemberGroup {
    MemberGroup {
        id: row.get("id"),
        room_id: row.get("room_id"),
        channel_id: row.get("channel_id"),
        name: row.get("name"),
        parent_group_id: row.get("parent_group_id"),
        deleted_at: row
            .get::<Option<String>, _>("deleted_at")
            .map(|s| parse_ts(&s)),
    }
}

fn group_from_pg(row: &PgRow) -> MemberGroup {
    MemberGroup {
        id: row.get("id"),
        room_id: row.get("room_id"),
        channel_id: row.get("channel_id"),
        name: row.get("name"),
        parent_group_id: row.get("parent_group_id"),
        deleted_at: row.get("deleted_at"),
    }
}

fn validate_member_tree(
    groups: &HashMap<String, MemberGroup>,
    members: &[Member],
) -> Result<(), DomainError> {
    let mut checked: HashSet<&str> = HashSet::new();
    for gid in groups.keys() {
        let mut visited: HashSet<&str> = HashSet::new();
        let mut cur = Some(gid.as_str());
        while let Some(id) = cur {
            if checked.contains(id) {
                break;
            }
            if !visited.insert(id) {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员分组树已损坏",
                ));
            }
            let Some(group) = groups.get(id) else {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员分组树已损坏",
                ));
            };
            cur = group.parent_group_id.as_deref();
        }
        checked.extend(visited);
    }
    for member in members {
        if let Some(ref gid) = member.group_id {
            if member.kind == MemberKind::Human || !groups.contains_key(gid) {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员分组树已损坏",
                ));
            }
        }
    }
    Ok(())
}

/// Walk subtree rooted at `root_id` in parent-before-child order so reversing yields
/// child-before-parent deletion order (honoring parent FK constraints).
fn walk_group_subtree_ordered(groups: &HashMap<String, MemberGroup>, root_id: &str) -> Vec<String> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for group in groups.values() {
        if let Some(pid) = group.parent_group_id.as_deref() {
            children.entry(pid).or_default().push(group.id.as_str());
        }
    }
    for kids in children.values_mut() {
        kids.sort_unstable();
    }
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![root_id];
    while let Some(gid) = stack.pop() {
        if seen.insert(gid) {
            order.push(gid.to_string());
            if let Some(kids) = children.get(gid) {
                for &kid in kids.iter().rev() {
                    stack.push(kid);
                }
            }
        }
    }
    order
}

fn workspace_paths_match(left: &str, right: &str) -> bool {
    if normalize_workspace_identity(left) == normalize_workspace_identity(right) {
        return true;
    }
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn validate_migration_target(
    source_status: &str,
    target_status: &str,
    source_working_path: &str,
    target_working_path: &str,
    source_member: &Member,
    target_members: &[Member],
    next_name: &str,
) -> Result<(), DomainError> {
    if source_status != "active" || target_status != "active" {
        return Err(DomainError::conflict(
            "channel_archived",
            "频道已归档，当前为只读",
        ));
    }
    if !workspace_paths_match(source_working_path, target_working_path) {
        return Err(DomainError::conflict(
            "channel_directory_mismatch",
            "目标频道工作目录与当前频道不一致，无法迁移",
        ));
    }
    if source_member.kind == MemberKind::Human {
        return Err(DomainError::invalid_input(
            "human_member_edit_forbidden",
            "不能编辑固定用户成员",
        ));
    }
    if target_members.iter().any(|m| m.name == next_name) {
        return Err(DomainError::conflict(
            "member_name_conflict",
            "目标频道中已有同名成员",
        ));
    }
    if let Some(ref sid) = source_member.session_id {
        if target_members.iter().any(|m| {
            m.session_id
                .as_deref()
                .is_some_and(|other| other.eq_ignore_ascii_case(sid))
        }) {
            return Err(DomainError::conflict(
                "member_session_conflict",
                "目标频道中已有绑定同一会话的成员",
            ));
        }
    }
    Ok(())
}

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

    /// Single-row SQL point lookup of a non-deleted member bound to `session_id`
    /// (case-insensitive) within `(room_id, channel_id)`.
    pub async fn find_member_by_session_id(
        &self,
        room_id: &str,
        channel_id: &str,
        session_id: &str,
    ) -> Result<Option<Member>, DomainError> {
        let trimmed = session_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = ?
                       AND channel_id = ?
                       AND is_deleted = 0
                       AND session_id IS NOT NULL
                       AND LOWER(session_id) = LOWER(?)
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(trimmed)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(member_from_sqlite))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = $1
                       AND channel_id = $2
                       AND NOT is_deleted
                       AND session_id IS NOT NULL
                       AND LOWER(session_id) = LOWER($3)
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(trimmed)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(member_from_pg))
            }
        }
    }

    /// Single-SQL cross-channel lookup of all active agent session bindings across active channels
    /// in `room_id`, ordered by channel display order (default first, then `created_at ASC, id ASC`).
    pub async fn list_room_active_agent_channel_bindings(
        &self,
        room_id: &str,
    ) -> Result<Vec<RoomAgentChannelBinding>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT DISTINCT
                            m.session_id,
                            c.id AS channel_id,
                            c.name AS channel_name,
                            c.is_default,
                            c.workspace_kind,
                            c.created_at AS channel_created_at
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id
                      AND c.id = m.channel_id
                      AND c.is_deleted = 0
                      AND c.status = 'active'
                     WHERE m.room_id = ?
                       AND m.is_deleted = 0
                       AND m.kind = 'agent'
                       AND m.session_id IS NOT NULL
                       AND TRIM(m.session_id) != ''
                     ORDER BY c.is_default DESC, c.created_at ASC, c.id ASC, m.session_id ASC",
                )
                .bind(room_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let wk_raw: String = r.get("workspace_kind");
                        RoomAgentChannelBinding {
                            session_id: r.get("session_id"),
                            channel_id: r.get("channel_id"),
                            channel_name: r.get("channel_name"),
                            is_default: r.get::<i64, _>("is_default") != 0,
                            workspace_kind: WorkspaceKind::parse(&wk_raw)
                                .unwrap_or(WorkspaceKind::Existing),
                        }
                    })
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT DISTINCT
                            m.session_id,
                            c.id AS channel_id,
                            c.name AS channel_name,
                            c.is_default,
                            c.workspace_kind,
                            c.created_at AS channel_created_at
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id
                      AND c.id = m.channel_id
                      AND NOT c.is_deleted
                      AND c.status = 'active'
                     WHERE m.room_id = $1
                       AND NOT m.is_deleted
                       AND m.kind = 'agent'
                       AND m.session_id IS NOT NULL
                       AND TRIM(m.session_id) != ''
                     ORDER BY c.is_default DESC, c.created_at ASC, c.id ASC, m.session_id ASC",
                )
                .bind(room_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let wk_raw: String = r.get("workspace_kind");
                        RoomAgentChannelBinding {
                            session_id: r.get("session_id"),
                            channel_id: r.get("channel_id"),
                            channel_name: r.get("channel_name"),
                            is_default: r.get("is_default"),
                            workspace_kind: WorkspaceKind::parse(&wk_raw)
                                .unwrap_or(WorkspaceKind::Existing),
                        }
                    })
                    .collect())
            }
        }
    }

    /// Count remaining active members across all non-deleted rooms and active channels
    /// that are bound to `session_id` (case-insensitive).
    pub async fn count_active_session_bindings(
        &self,
        session_id: &str,
    ) -> Result<i64, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT COUNT(*)
                 FROM members m
                 INNER JOIN channels c
                   ON c.room_id = m.room_id
                  AND c.id = m.channel_id
                  AND c.is_deleted = 0
                  AND c.status = 'active'
                 INNER JOIN rooms r
                   ON r.id = m.room_id
                  AND r.is_deleted = 0
                 WHERE m.is_deleted = 0
                   AND m.session_id IS NOT NULL
                   AND LOWER(m.session_id) = LOWER(?)",
            )
            .bind(session_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT COUNT(*)
                 FROM members m
                 INNER JOIN channels c
                   ON c.room_id = m.room_id
                  AND c.id = m.channel_id
                  AND NOT c.is_deleted
                  AND c.status = 'active'
                 INNER JOIN rooms r
                   ON r.id = m.room_id
                  AND NOT r.is_deleted
                 WHERE NOT m.is_deleted
                   AND m.session_id IS NOT NULL
                   AND LOWER(m.session_id) = LOWER($1)",
            )
            .bind(session_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
        }
    }

    /// List all remaining active member bindings for `session_id` across all non-deleted rooms
    /// and active channels.
    pub async fn list_active_session_bindings(
        &self,
        session_id: &str,
    ) -> Result<Vec<ActiveSessionBinding>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT m.room_id, m.channel_id, m.id AS member_id, m.name AS member_name
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id
                      AND c.id = m.channel_id
                      AND c.is_deleted = 0
                      AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id
                      AND r.is_deleted = 0
                     WHERE m.is_deleted = 0
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER(?)
                     ORDER BY m.room_id ASC, m.channel_id ASC, m.id ASC",
                )
                .bind(session_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| ActiveSessionBinding {
                        room_id: r.get("room_id"),
                        channel_id: r.get("channel_id"),
                        member_id: r.get("member_id"),
                        member_name: r.get("member_name"),
                    })
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT m.room_id, m.channel_id, m.id AS member_id, m.name AS member_name
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id
                      AND c.id = m.channel_id
                      AND NOT c.is_deleted
                      AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id
                      AND NOT r.is_deleted
                     WHERE NOT m.is_deleted
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER($1)
                     ORDER BY m.room_id ASC, m.channel_id ASC, m.id ASC",
                )
                .bind(session_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| ActiveSessionBinding {
                        room_id: r.get("room_id"),
                        channel_id: r.get("channel_id"),
                        member_id: r.get("member_id"),
                        member_name: r.get("member_name"),
                    })
                    .collect())
            }
        }
    }

    /// List all non-deleted bound agent members across non-deleted rooms and active channels
    /// joined with their session runtime, current presence, and current activity in a single query.
    pub async fn list_active_bound_sessions(
        &self,
    ) -> Result<Vec<ActiveBoundSessionRow>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT m.room_id,
                            m.channel_id,
                            m.id AS member_id,
                            m.session_id,
                            COALESCE(NULLIF(TRIM(s.runtime), ''), 'codex') AS runtime,
                            m.presence AS current_presence,
                            m.activity AS current_activity,
                            m.hosting_mode
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND c.is_deleted = 0 AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND r.is_deleted = 0
                     LEFT JOIN sessions s
                       ON s.room_id = m.room_id AND LOWER(s.id) = LOWER(m.session_id)
                     WHERE m.is_deleted = 0
                       AND m.kind = 'agent'
                       AND m.session_id IS NOT NULL
                       AND TRIM(m.session_id) != ''
                     ORDER BY m.room_id ASC, m.channel_id ASC, m.id ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let presence_raw: String = r.get("current_presence");
                        let hosting_raw: String = r.get("hosting_mode");
                        ActiveBoundSessionRow {
                            room_id: r.get("room_id"),
                            channel_id: r.get("channel_id"),
                            member_id: r.get("member_id"),
                            session_id: r.get("session_id"),
                            runtime: r.get("runtime"),
                            current_presence: Presence::parse(&presence_raw)
                                .unwrap_or(Presence::Unknown),
                            current_activity: r.get("current_activity"),
                            hosting_mode: HostingMode::parse(&hosting_raw)
                                .unwrap_or(HostingMode::Managed),
                        }
                    })
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT m.room_id,
                            m.channel_id,
                            m.id AS member_id,
                            m.session_id,
                            COALESCE(NULLIF(TRIM(s.runtime), ''), 'codex') AS runtime,
                            m.presence AS current_presence,
                            m.activity AS current_activity,
                            m.hosting_mode
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     LEFT JOIN sessions s
                       ON s.room_id = m.room_id AND LOWER(s.id) = LOWER(m.session_id)
                     WHERE NOT m.is_deleted
                       AND m.kind = 'agent'
                       AND m.session_id IS NOT NULL
                       AND TRIM(m.session_id) != ''
                     ORDER BY m.room_id ASC, m.channel_id ASC, m.id ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let presence_raw: String = r.get("current_presence");
                        let hosting_raw: String = r.get("hosting_mode");
                        ActiveBoundSessionRow {
                            room_id: r.get("room_id"),
                            channel_id: r.get("channel_id"),
                            member_id: r.get("member_id"),
                            session_id: r.get("session_id"),
                            runtime: r.get("runtime"),
                            current_presence: Presence::parse(&presence_raw)
                                .unwrap_or(Presence::Unknown),
                            current_activity: r.get("current_activity"),
                            hosting_mode: HostingMode::parse(&hosting_raw)
                                .unwrap_or(HostingMode::Managed),
                        }
                    })
                    .collect())
            }
        }
    }

    /// Update a session's stored name across all rooms where it exists and append `session`
    /// room events for every active channel referencing it.
    pub async fn update_session_name_globally(
        &self,
        session_id: &str,
        new_name: &str,
        now: DateTime<Utc>,
    ) -> Result<Vec<String>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let now_str = format_ts(now);
                let updated_rooms: Vec<String> = sqlx::query_scalar(
                    "UPDATE sessions SET name = ?, updated_at = ?
                     WHERE LOWER(id) = LOWER(?)
                     RETURNING room_id",
                )
                .bind(new_name)
                .bind(&now_str)
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                if !updated_rooms.is_empty() {
                    let room_set: HashSet<&str> =
                        updated_rooms.iter().map(String::as_str).collect();
                    let bound_rows = sqlx::query(
                        "SELECT DISTINCT m.room_id, m.channel_id
                         FROM members m
                         INNER JOIN channels c
                           ON c.room_id = m.room_id AND c.id = m.channel_id
                          AND c.is_deleted = 0 AND c.status = 'active'
                         INNER JOIN rooms r
                           ON r.id = m.room_id AND r.is_deleted = 0
                         WHERE m.is_deleted = 0
                           AND m.session_id IS NOT NULL
                           AND LOWER(m.session_id) = LOWER(?)
                         ORDER BY m.room_id ASC, m.channel_id ASC",
                    )
                    .bind(session_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    let mut notified_channels = Vec::new();
                    for row in bound_rows {
                        let r_id: String = row.get("room_id");
                        let c_id: String = row.get("channel_id");
                        if room_set.contains(r_id.as_str()) {
                            sqlx::query(
                                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                                 VALUES (?, ?, 'session', ?, NULL, ?)",
                            )
                            .bind(&r_id)
                            .bind(&c_id)
                            .bind(session_id)
                            .bind(&now_str)
                            .execute(&mut *tx)
                            .await
                            .map_err(map_sqlx_error)?;
                            notified_channels.push(c_id);
                        }
                    }
                    tx.commit().await.map_err(map_sqlx_error)?;
                    self.notify_channel_events(notified_channels.iter().map(String::as_str));
                    return Ok(updated_rooms);
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(updated_rooms)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                let session_rooms: Vec<String> = sqlx::query_scalar(
                    "SELECT DISTINCT room_id FROM sessions
                     WHERE LOWER(id) = LOWER($1)
                     ORDER BY room_id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let pre_bound_rows = sqlx::query(
                    "SELECT DISTINCT m.room_id, m.channel_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     WHERE NOT m.is_deleted
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER($1)
                     ORDER BY m.room_id ASC, m.channel_id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let pre_targets: Vec<(String, String)> = pre_bound_rows
                    .iter()
                    .map(|row| (row.get("room_id"), row.get("channel_id")))
                    .collect();
                let (ordered_rooms, ordered_channels) =
                    collect_ordered_room_and_channel_locks(session_rooms, pre_targets);
                for r_id in &ordered_rooms {
                    lock_room_pg(&mut tx, r_id).await?;
                }
                lock_channels_pg(&mut tx, &ordered_channels).await?;

                let updated_rooms: Vec<String> = sqlx::query_scalar(
                    "UPDATE sessions SET name = $1, updated_at = $2
                     WHERE LOWER(id) = LOWER($3)
                     RETURNING room_id",
                )
                .bind(new_name)
                .bind(now)
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                if !updated_rooms.is_empty() {
                    let room_set: HashSet<&str> =
                        updated_rooms.iter().map(String::as_str).collect();
                    let bound_rows = sqlx::query(
                        "SELECT DISTINCT m.room_id, m.channel_id
                         FROM members m
                         INNER JOIN channels c
                           ON c.room_id = m.room_id AND c.id = m.channel_id
                          AND NOT c.is_deleted AND c.status = 'active'
                         INNER JOIN rooms r
                           ON r.id = m.room_id AND NOT r.is_deleted
                         WHERE NOT m.is_deleted
                           AND m.session_id IS NOT NULL
                           AND LOWER(m.session_id) = LOWER($1)
                         ORDER BY m.room_id ASC, m.channel_id ASC",
                    )
                    .bind(session_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    let mut notified_channels = Vec::new();
                    for row in bound_rows {
                        let r_id: String = row.get("room_id");
                        let c_id: String = row.get("channel_id");
                        if room_set.contains(r_id.as_str()) {
                            sqlx::query(
                                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                                 VALUES ($1, $2, 'session', $3, NULL, $4)",
                            )
                            .bind(&r_id)
                            .bind(&c_id)
                            .bind(session_id)
                            .bind(now)
                            .execute(&mut *tx)
                            .await
                            .map_err(map_sqlx_error)?;
                            notified_channels.push(c_id);
                        }
                    }
                    tx.commit().await.map_err(map_sqlx_error)?;
                    self.notify_channel_events(notified_channels.iter().map(String::as_str));
                    return Ok(updated_rooms);
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(updated_rooms)
            }
        }
    }

    /// Look up a session by ID (case-insensitive) across all non-deleted rooms.
    pub async fn find_session_globally(
        &self,
        session_id: &str,
    ) -> Result<Option<GlobalSessionRecord>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT s.id, s.room_id, s.name, s.provider, s.runtime, s.presence, s.model, s.reasoning_effort, s.observed_at, r.workspace_path
                     FROM sessions s
                     INNER JOIN rooms r ON r.id = s.room_id AND r.is_deleted = 0
                     WHERE LOWER(s.id) = LOWER(?)
                     ORDER BY s.rowid DESC
                     LIMIT 1",
                )
                .bind(session_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.map(|r| {
                    let runtime: String = r.get("runtime");
                    let presence_raw: String = r.get("presence");
                    GlobalSessionRecord {
                        room_id: r.get("room_id"),
                        workspace_path: r.get("workspace_path"),
                        session: Session {
                            id: r.get("id"),
                            name: r.get("name"),
                            provider: r.get("provider"),
                            can_rename: runtime == "codex",
                            runtime,
                            model: r.get("model"),
                            reasoning_effort: r.get("reasoning_effort"),
                            presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
                            observed_at: r
                                .get::<Option<String>, _>("observed_at")
                                .map(|s| parse_ts(&s)),
                        },
                    }
                }))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT s.id, s.room_id, s.name, s.provider, s.runtime, s.presence, s.model, s.reasoning_effort, s.observed_at, r.workspace_path
                     FROM sessions s
                     INNER JOIN rooms r ON r.id = s.room_id AND NOT r.is_deleted
                     WHERE LOWER(s.id) = LOWER($1)
                     ORDER BY s.insertion_order DESC
                     LIMIT 1",
                )
                .bind(session_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.map(|r| {
                    let runtime: String = r.get("runtime");
                    let presence_raw: String = r.get("presence");
                    GlobalSessionRecord {
                        room_id: r.get("room_id"),
                        workspace_path: r.get("workspace_path"),
                        session: Session {
                            id: r.get("id"),
                            name: r.get("name"),
                            provider: r.get("provider"),
                            can_rename: runtime == "codex",
                            runtime,
                            model: r.get("model"),
                            reasoning_effort: r.get("reasoning_effort"),
                            presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
                            observed_at: r.get("observed_at"),
                        },
                    }
                }))
            }
        }
    }

    /// Look up `(runtime, model, reasoning_effort)` for a session ID across active rooms.
    pub async fn find_session_model_and_effort_globally(
        &self,
        session_id: &str,
    ) -> Result<Option<(String, Option<String>, Option<String>)>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT s.runtime, s.model, s.reasoning_effort
                     FROM sessions s
                     INNER JOIN rooms r ON r.id = s.room_id AND r.is_deleted = 0
                     WHERE LOWER(s.id) = LOWER(?)
                     ORDER BY s.rowid DESC
                     LIMIT 1",
                )
                .bind(session_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.map(|r| (r.get("runtime"), r.get("model"), r.get("reasoning_effort"))))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT s.runtime, s.model, s.reasoning_effort
                     FROM sessions s
                     INNER JOIN rooms r ON r.id = s.room_id AND NOT r.is_deleted
                     WHERE LOWER(s.id) = LOWER($1)
                     ORDER BY s.insertion_order DESC
                     LIMIT 1",
                )
                .bind(session_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.map(|r| (r.get("runtime"), r.get("model"), r.get("reasoning_effort"))))
            }
        }
    }

    /// Mark a session `offline` across all stored room session rows (case-insensitive).
    pub async fn mark_session_offline_globally(
        &self,
        session_id: &str,
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(now);
                sqlx::query(
                    "UPDATE sessions
                     SET presence = 'offline', observed_at = ?, updated_at = ?
                     WHERE LOWER(id) = LOWER(?)",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                let session_rooms: Vec<String> = sqlx::query_scalar(
                    "SELECT DISTINCT room_id FROM sessions
                     WHERE LOWER(id) = LOWER($1)
                     ORDER BY room_id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let bound_rows = sqlx::query(
                    "SELECT DISTINCT m.room_id, m.channel_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     WHERE NOT m.is_deleted
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER($1)
                     ORDER BY m.room_id ASC, m.channel_id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let bound_targets: Vec<(String, String)> = bound_rows
                    .iter()
                    .map(|row| (row.get("room_id"), row.get("channel_id")))
                    .collect();
                let (ordered_rooms, ordered_channels) =
                    collect_ordered_room_and_channel_locks(session_rooms, bound_targets);
                for r_id in &ordered_rooms {
                    lock_room_pg(&mut tx, r_id).await?;
                }
                lock_channels_pg(&mut tx, &ordered_channels).await?;

                sqlx::query(
                    "UPDATE sessions
                     SET presence = 'offline', observed_at = $1, updated_at = $1
                     WHERE LOWER(id) = LOWER($2)",
                )
                .bind(now)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    /// Mark a closed session and all of its active bound members `offline` using the current UTC
    /// timestamp (aligned with desktop-exit persistence).
    pub async fn mark_session_and_members_offline_now(
        &self,
        session_id: &str,
        activity: &str,
        activity_source: &str,
    ) -> Result<(), DomainError> {
        let now = Utc::now();
        let bindings = self.list_active_session_bindings(session_id).await?;
        if let Some(first) = bindings.first() {
            self.update_member_and_session_presence_atomic(
                &first.room_id,
                &first.channel_id,
                &first.member_id,
                session_id,
                Presence::Offline,
                activity,
                activity_source,
                None,
                None,
                None,
                now,
            )
            .await?;
        }
        self.mark_session_offline_globally(session_id, now).await
    }

    /// Atomically update a session's presence (plus optional name/model/reasoning_effort) and all
    /// active members bound to that session, append `'room'` events, and return the refreshed member.
    #[allow(clippy::too_many_arguments)]
    pub async fn update_member_and_session_presence_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        session_id: &str,
        presence: Presence,
        activity: &str,
        activity_source: &str,
        session_name: Option<&str>,
        session_model: Option<&str>,
        session_reasoning_effort: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Member, DomainError> {
        self.update_member_and_session_presence_inner(
            room_id,
            channel_id,
            member_id,
            session_id,
            presence,
            activity,
            activity_source,
            session_name,
            session_model,
            session_reasoning_effort,
            now,
            false,
        )
        .await
    }

    /// Same as [`Self::update_member_and_session_presence_atomic`], but verifies inside the write
    /// transaction that `(room_id, channel_id, member_id)` is still active and bound to
    /// `session_id`; otherwise rolls back with `409 session_binding_changed` (matching Python
    /// `resume_member` `phase="binding_check"`).
    #[allow(clippy::too_many_arguments)]
    pub async fn update_member_and_session_presence_for_resume_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        session_id: &str,
        presence: Presence,
        activity: &str,
        activity_source: &str,
        session_name: Option<&str>,
        session_model: Option<&str>,
        session_reasoning_effort: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Member, DomainError> {
        self.update_member_and_session_presence_inner(
            room_id,
            channel_id,
            member_id,
            session_id,
            presence,
            activity,
            activity_source,
            session_name,
            session_model,
            session_reasoning_effort,
            now,
            true,
        )
        .await
    }

    /// Update `sessions.model` and/or `sessions.reasoning_effort` for `(room_id, session_id)`
    /// (`None` preserves the existing value; `Some(None)` explicitly clears `reasoning_effort` to
    /// `NULL`) and append `kind='session'` events to all active channels in `room_id` bound to
    /// that session (without overwriting concurrent `name`/`presence` updates).
    pub async fn update_session_model_atomic(
        &self,
        room_id: &str,
        session_id: &str,
        model: Option<&str>,
        reasoning_effort: Option<Option<&str>>,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(now);
                let current = sqlx::query(
                    "SELECT model, reasoning_effort FROM sessions WHERE room_id = ? AND LOWER(id) = LOWER(?)",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let Some(row) = current else {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                };
                let existing_model: Option<String> = row.get("model");
                let existing_effort: Option<String> = row.get("reasoning_effort");
                let next_model = model.or(existing_model.as_deref());
                let next_effort = match reasoning_effort {
                    Some(v) => v,
                    None => existing_effort.as_deref(),
                };
                if existing_model.as_deref() == next_model
                    && existing_effort.as_deref() == next_effort
                {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                }
                sqlx::query(
                    "UPDATE sessions SET model = ?, reasoning_effort = ?, updated_at = ?
                     WHERE room_id = ? AND LOWER(id) = LOWER(?)",
                )
                .bind(next_model)
                .bind(next_effort)
                .bind(&ts)
                .bind(room_id)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let channels: Vec<String> = sqlx::query_scalar(
                    "SELECT DISTINCT m.channel_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND c.is_deleted = 0 AND c.status = 'active'
                     WHERE m.room_id = ? AND m.is_deleted = 0
                       AND m.session_id IS NOT NULL AND LOWER(m.session_id) = LOWER(?)
                     ORDER BY m.channel_id ASC",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for cid in &channels {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'session', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(cid)
                    .bind(session_id)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(channels.iter().map(String::as_str));
                Ok(true)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                let current = sqlx::query(
                    "SELECT model, reasoning_effort FROM sessions WHERE room_id = $1 AND LOWER(id) = LOWER($2)",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let Some(row) = current else {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                };
                let existing_model: Option<String> = row.get("model");
                let existing_effort: Option<String> = row.get("reasoning_effort");
                let next_model = model.or(existing_model.as_deref());
                let next_effort = match reasoning_effort {
                    Some(v) => v,
                    None => existing_effort.as_deref(),
                };
                if existing_model.as_deref() == next_model
                    && existing_effort.as_deref() == next_effort
                {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                }
                let channels: Vec<String> = sqlx::query_scalar(
                    "SELECT DISTINCT m.channel_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     WHERE m.room_id = $1 AND NOT m.is_deleted
                       AND m.session_id IS NOT NULL AND LOWER(m.session_id) = LOWER($2)
                     ORDER BY m.channel_id ASC",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let lock_pairs: Vec<(String, String)> = channels
                    .iter()
                    .map(|cid| (room_id.to_string(), cid.clone()))
                    .collect();
                lock_channels_pg(&mut tx, &lock_pairs).await?;
                sqlx::query(
                    "UPDATE sessions SET model = $1, reasoning_effort = $2, updated_at = $3
                     WHERE room_id = $4 AND LOWER(id) = LOWER($5)",
                )
                .bind(next_model)
                .bind(next_effort)
                .bind(now)
                .bind(room_id)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for cid in &channels {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'session', $3, NULL, $4)",
                    )
                    .bind(room_id)
                    .bind(cid)
                    .bind(session_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(channels.iter().map(String::as_str));
                Ok(true)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn update_member_and_session_presence_inner(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        session_id: &str,
        presence: Presence,
        activity: &str,
        activity_source: &str,
        session_name: Option<&str>,
        session_model: Option<&str>,
        session_reasoning_effort: Option<&str>,
        now: DateTime<Utc>,
        verify_target_binding: bool,
    ) -> Result<Member, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(now);

                if verify_target_binding {
                    let current_sid: Option<Option<String>> = sqlx::query_scalar(
                        "SELECT session_id FROM members
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    let bound_matches = current_sid
                        .flatten()
                        .is_some_and(|sid| sid.eq_ignore_ascii_case(session_id));
                    if !bound_matches {
                        return Err(DomainError::conflict(
                            "session_binding_changed",
                            "成员会话绑定已变更",
                        ));
                    }
                }

                sqlx::query(
                    "UPDATE sessions
                     SET presence = ?,
                         observed_at = ?,
                         updated_at = ?,
                         name = COALESCE(?, name),
                         model = COALESCE(?, model),
                         reasoning_effort = COALESCE(?, reasoning_effort)
                     WHERE LOWER(id) = LOWER(?)",
                )
                .bind(presence.as_str())
                .bind(&ts)
                .bind(&ts)
                .bind(session_name)
                .bind(session_model)
                .bind(session_reasoning_effort)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let bound_rows = sqlx::query(
                    "SELECT m.room_id, m.channel_id, m.id AS member_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND c.is_deleted = 0 AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND r.is_deleted = 0
                     WHERE m.is_deleted = 0
                       AND m.hosting_mode = 'managed'
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER(?)",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut event_channels: HashSet<(String, String)> = HashSet::new();
                event_channels.insert((room_id.to_string(), channel_id.to_string()));
                for r in &bound_rows {
                    let b_room: String = r.get("room_id");
                    let b_ch: String = r.get("channel_id");
                    let b_mid: String = r.get("member_id");
                    sqlx::query(
                        "UPDATE members
                         SET presence = ?, activity = ?, activity_source = ?, observed_at = ?, updated_at = ?
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(presence.as_str())
                    .bind(activity)
                    .bind(activity_source)
                    .bind(&ts)
                    .bind(&ts)
                    .bind(&b_room)
                    .bind(&b_ch)
                    .bind(&b_mid)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    event_channels.insert((b_room, b_ch));
                }

                // Ensure the target member itself is updated even if session_id casing/state differed.
                sqlx::query(
                    "UPDATE members
                     SET presence = ?, activity = ?, activity_source = ?, observed_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(presence.as_str())
                .bind(activity)
                .bind(activity_source)
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut sorted_channels: Vec<(String, String)> =
                    event_channels.into_iter().collect();
                sorted_channels.sort();
                for (r_id, c_id) in &sorted_channels {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'room', ?, NULL, ?)",
                    )
                    .bind(r_id)
                    .bind(c_id)
                    .bind(r_id)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let refreshed = member_from_sqlite(&row);

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(sorted_channels.iter().map(|(_, c)| c.as_str()));
                Ok(refreshed)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                let session_rooms: Vec<String> = sqlx::query_scalar(
                    "SELECT DISTINCT room_id FROM sessions
                     WHERE LOWER(id) = LOWER($1)
                     ORDER BY room_id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let pre_bound_rows = sqlx::query(
                    "SELECT m.room_id, m.channel_id, m.id AS member_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     WHERE NOT m.is_deleted
                       AND m.hosting_mode = 'managed'
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER($1)
                     ORDER BY m.room_id ASC, m.channel_id ASC, m.id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut channel_targets: Vec<(String, String)> =
                    vec![(room_id.to_string(), channel_id.to_string())];
                for r in &pre_bound_rows {
                    channel_targets.push((r.get("room_id"), r.get("channel_id")));
                }
                let mut extra_rooms = session_rooms;
                extra_rooms.push(room_id.to_string());
                let (ordered_rooms, ordered_channels) =
                    collect_ordered_room_and_channel_locks(extra_rooms, channel_targets);
                for r_id in &ordered_rooms {
                    lock_room_pg(&mut tx, r_id).await?;
                }
                lock_channels_pg(&mut tx, &ordered_channels).await?;

                if verify_target_binding {
                    let current_sid: Option<Option<String>> = sqlx::query_scalar(
                        "SELECT session_id FROM members
                         WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    let bound_matches = current_sid
                        .flatten()
                        .is_some_and(|sid| sid.eq_ignore_ascii_case(session_id));
                    if !bound_matches {
                        return Err(DomainError::conflict(
                            "session_binding_changed",
                            "成员会话绑定已变更",
                        ));
                    }
                }

                sqlx::query(
                    "UPDATE sessions
                     SET presence = $1,
                         observed_at = $2,
                         updated_at = $2,
                         name = COALESCE($3, name),
                         model = COALESCE($4, model),
                         reasoning_effort = COALESCE($5, reasoning_effort)
                     WHERE LOWER(id) = LOWER($6)",
                )
                .bind(presence.as_str())
                .bind(now)
                .bind(session_name)
                .bind(session_model)
                .bind(session_reasoning_effort)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let bound_rows = sqlx::query(
                    "SELECT m.room_id, m.channel_id, m.id AS member_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     WHERE NOT m.is_deleted
                       AND m.hosting_mode = 'managed'
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER($1)
                     ORDER BY m.room_id ASC, m.channel_id ASC, m.id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut event_channels: HashSet<(String, String)> = HashSet::new();
                event_channels.insert((room_id.to_string(), channel_id.to_string()));
                for r in &bound_rows {
                    let b_room: String = r.get("room_id");
                    let b_ch: String = r.get("channel_id");
                    let b_mid: String = r.get("member_id");
                    sqlx::query(
                        "UPDATE members
                         SET presence = $1, activity = $2, activity_source = $3, observed_at = $4, updated_at = $4
                         WHERE room_id = $5 AND channel_id = $6 AND id = $7 AND NOT is_deleted",
                    )
                    .bind(presence.as_str())
                    .bind(activity)
                    .bind(activity_source)
                    .bind(now)
                    .bind(&b_room)
                    .bind(&b_ch)
                    .bind(&b_mid)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    event_channels.insert((b_room, b_ch));
                }

                sqlx::query(
                    "UPDATE members
                     SET presence = $1, activity = $2, activity_source = $3, observed_at = $4, updated_at = $4
                     WHERE room_id = $5 AND channel_id = $6 AND id = $7 AND NOT is_deleted",
                )
                .bind(presence.as_str())
                .bind(activity)
                .bind(activity_source)
                .bind(now)
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut sorted_channels: Vec<(String, String)> =
                    event_channels.into_iter().collect();
                sorted_channels.sort();
                for (r_id, c_id) in &sorted_channels {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'room', $3, NULL, $4)",
                    )
                    .bind(r_id)
                    .bind(c_id)
                    .bind(r_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let refreshed = member_from_pg(&row);

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(sorted_channels.iter().map(|(_, c)| c.as_str()));
                Ok(refreshed)
            }
        }
    }

    /// Atomically update an active agent member's `hosting_mode` (and optional `activity` text)
    /// and append a `'member'` room event when modified.
    pub async fn update_member_hosting_mode_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        hosting_mode: HostingMode,
        activity: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Member, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let mut member = member_from_sqlite(&row);
                if member.kind == MemberKind::Human {
                    return Err(DomainError::invalid_input(
                        "human_member_edit_forbidden",
                        "不能编辑固定用户成员",
                    ));
                }

                let next_activity = activity.unwrap_or(&member.activity).to_string();
                let changed =
                    member.hosting_mode != hosting_mode || member.activity != next_activity;
                member.hosting_mode = hosting_mode;
                member.activity = next_activity;
                member.validate()?;

                if changed {
                    let ts = format_ts(now);
                    sqlx::query(
                        "UPDATE members
                         SET hosting_mode = ?, activity = ?, updated_at = ?
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(member.hosting_mode.as_str())
                    .bind(&member.activity)
                    .bind(&ts)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'member', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                if changed {
                    self.notify_channel_event(channel_id);
                }
                Ok(member)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let mut member = member_from_pg(&row);
                if member.kind == MemberKind::Human {
                    return Err(DomainError::invalid_input(
                        "human_member_edit_forbidden",
                        "不能编辑固定用户成员",
                    ));
                }

                let next_activity = activity.unwrap_or(&member.activity).to_string();
                let changed =
                    member.hosting_mode != hosting_mode || member.activity != next_activity;
                member.hosting_mode = hosting_mode;
                member.activity = next_activity;
                member.validate()?;

                if changed {
                    sqlx::query(
                        "UPDATE members
                         SET hosting_mode = $1, activity = $2, updated_at = $3
                         WHERE room_id = $4 AND channel_id = $5 AND id = $6 AND NOT is_deleted",
                    )
                    .bind(member.hosting_mode.as_str())
                    .bind(&member.activity)
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'member', $3, NULL, $4)",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                if changed {
                    self.notify_channel_event(channel_id);
                }
                Ok(member)
            }
        }
    }

    /// Lightweight update recording when an external (non-managed) session last interacted with
    /// Conflua APIs for a given channel member.
    pub async fn touch_member_external_seen(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        seen_at: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(seen_at);
                let affected = sqlx::query(
                    "UPDATE members
                     SET last_external_seen_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let affected = sqlx::query(
                    "UPDATE members
                     SET last_external_seen_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(seen_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
        };
        Ok(affected > 0)
    }

    /// Append `'session'` room events to every OTHER active channel in `room_id` that has an
    /// active agent member bound to any session in `session_ids` (mirroring Python
    /// `record_session_changes` so sibling channels refresh `joinedChannels`).
    pub async fn record_session_changes_for_other_channels(
        &self,
        room_id: &str,
        session_ids: &[String],
        exclude_channel_ids: &[&str],
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let target_lowers: HashSet<String> = session_ids
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if target_lowers.is_empty() {
            return Ok(());
        }
        let excluded: HashSet<&str> = exclude_channel_ids.iter().copied().collect();

        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(now);
                let rows = sqlx::query(
                    "SELECT DISTINCT m.channel_id, m.session_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND c.is_deleted = 0 AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND r.is_deleted = 0
                     WHERE m.room_id = ?
                       AND m.kind = 'agent'
                       AND m.is_deleted = 0
                       AND m.session_id IS NOT NULL
                     ORDER BY m.channel_id ASC, m.session_id ASC",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut affected: Vec<(String, String)> = rows
                    .into_iter()
                    .filter_map(|row| {
                        let cid: String = row.get("channel_id");
                        let sid: String = row.get("session_id");
                        if !excluded.contains(cid.as_str())
                            && target_lowers.contains(&sid.to_ascii_lowercase())
                        {
                            Some((cid, sid))
                        } else {
                            None
                        }
                    })
                    .collect();
                affected.sort();
                affected.dedup();

                for (cid, sid) in &affected {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'session', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(cid)
                    .bind(sid)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(affected.iter().map(|(cid, _)| cid.as_str()));
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                let rows = sqlx::query(
                    "SELECT DISTINCT m.channel_id, m.session_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     WHERE m.room_id = $1
                       AND m.kind = 'agent'
                       AND NOT m.is_deleted
                       AND m.session_id IS NOT NULL
                     ORDER BY m.channel_id ASC, m.session_id ASC",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut affected: Vec<(String, String)> = rows
                    .into_iter()
                    .filter_map(|row| {
                        let cid: String = row.get("channel_id");
                        let sid: String = row.get("session_id");
                        if !excluded.contains(cid.as_str())
                            && target_lowers.contains(&sid.to_ascii_lowercase())
                        {
                            Some((cid, sid))
                        } else {
                            None
                        }
                    })
                    .collect();
                affected.sort();
                affected.dedup();

                if !affected.is_empty() {
                    let lock_pairs: Vec<(String, String)> = affected
                        .iter()
                        .map(|(cid, _)| (room_id.to_string(), cid.clone()))
                        .collect();
                    lock_channels_pg(&mut tx, &lock_pairs).await?;
                    for (cid, sid) in &affected {
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'session', $3, NULL, $4)",
                        )
                        .bind(room_id)
                        .bind(cid)
                        .bind(sid)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                    }
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(affected.iter().map(|(cid, _)| cid.as_str()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{migrate_sqlite, open_sqlite_pool};
    use conflua_domain::models::{Channel, ChannelStatus, Room, Session, WorkspaceKind};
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
}
