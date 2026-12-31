use std::collections::{BTreeSet, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    Channel, ChannelStatus, HostingMode, Member, MemberGroup, MemberKind, Presence, Room, Session,
    WorkspaceKind,
};
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use super::locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_channels_pg, lock_room_pg,
    lock_workspace_pg,
};
use super::{escape_like, format_ts, map_sqlx_error, parse_ts, PoolRef, Storage};
use crate::pool::DbPool;

/// SQL-pushed filter criteria for listing channels in a room.
#[derive(Debug, Clone, Default)]
pub struct ChannelListFilter<'a> {
    pub status: Option<&'a str>,
    pub keyword: Option<&'a str>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

/// Paginated result returned by [`Storage::list_channels_filtered`].
#[derive(Debug, Clone)]
pub struct ChannelListPage {
    pub channels: Vec<Channel>,
    pub total: usize,
}

/// Result counts returned by [`Storage::clear_channel_atomic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearChannelResult {
    pub removed_messages: u64,
    pub removed_deliveries: u64,
    pub removed_context_queries: u64,
    pub removed_members: u64,
    pub clear_event_id: i64,
}

fn room_from_sqlite(row: &SqliteRow) -> Room {
    Room {
        id: row.get("id"),
        name: row.get("name"),
        workspace_path: row.get("workspace_path"),
        raw_workspace_path: row.get("raw_workspace_path"),
        description: row.get("description"),
        created_at: row
            .get::<Option<String>, _>("created_at")
            .map(|s| parse_ts(&s)),
        archived_at: row
            .get::<Option<String>, _>("deleted_at")
            .map(|s| parse_ts(&s)),
        repository_key: None,
    }
}

fn room_from_pg(row: &PgRow) -> Room {
    Room {
        id: row.get("id"),
        name: row.get("name"),
        workspace_path: row.get("workspace_path"),
        raw_workspace_path: row.get("raw_workspace_path"),
        description: row.get("description"),
        created_at: row.get("created_at"),
        archived_at: row.get("deleted_at"),
        repository_key: None,
    }
}

fn channel_from_sqlite(row: &SqliteRow) -> Channel {
    let status_raw: String = row.get("status");
    let kind_raw: String = row.get("workspace_kind");
    Channel {
        id: row.get("id"),
        room_id: row.get("room_id"),
        name: row.get("name"),
        description: row.get("description"),
        working_path: row
            .get::<Option<String>, _>("worktree_path")
            .unwrap_or_default(),
        is_default: row.get::<i64, _>("is_default") != 0,
        status: ChannelStatus::parse(&status_raw).unwrap_or(ChannelStatus::Active),
        workspace_kind: WorkspaceKind::parse(&kind_raw).unwrap_or(WorkspaceKind::Existing),
        branch: row.get("branch"),
        base_branch: row.get("base_branch"),
        base_commit: row.get("base_commit"),
        created_at: row
            .get::<Option<String>, _>("created_at")
            .map(|s| parse_ts(&s)),
        archived_at: row
            .get::<Option<String>, _>("archived_at")
            .map(|s| parse_ts(&s)),
    }
}

fn channel_from_pg(row: &PgRow) -> Channel {
    let status_raw: String = row.get("status");
    let kind_raw: String = row.get("workspace_kind");
    Channel {
        id: row.get("id"),
        room_id: row.get("room_id"),
        name: row.get("name"),
        description: row.get("description"),
        working_path: row
            .get::<Option<String>, _>("worktree_path")
            .unwrap_or_default(),
        is_default: row.get("is_default"),
        status: ChannelStatus::parse(&status_raw).unwrap_or(ChannelStatus::Active),
        workspace_kind: WorkspaceKind::parse(&kind_raw).unwrap_or(WorkspaceKind::Existing),
        branch: row.get("branch"),
        base_branch: row.get("base_branch"),
        base_commit: row.get("base_commit"),
        created_at: row.get("created_at"),
        archived_at: row.get("archived_at"),
    }
}

fn session_from_sqlite(row: &SqliteRow) -> Session {
    let runtime: String = row.get("runtime");
    let presence_raw: String = row.get("presence");
    Session {
        id: row.get("id"),
        name: row.get("name"),
        provider: row.get("provider"),
        can_rename: runtime == "codex",
        runtime,
        model: row.get("model"),
        reasoning_effort: row.get("reasoning_effort"),
        presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
        observed_at: row
            .get::<Option<String>, _>("observed_at")
            .map(|s| parse_ts(&s)),
    }
}

fn session_from_pg(row: &PgRow) -> Session {
    let runtime: String = row.get("runtime");
    let presence_raw: String = row.get("presence");
    Session {
        id: row.get("id"),
        name: row.get("name"),
        provider: row.get("provider"),
        can_rename: runtime == "codex",
        runtime,
        model: row.get("model"),
        reasoning_effort: row.get("reasoning_effort"),
        presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
        observed_at: row.get("observed_at"),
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

fn workspace_path_identity(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed
    }
}

fn offline_session_activity(runtime: Option<&str>) -> (&'static str, &'static str) {
    match runtime.map(str::trim) {
        Some("antigravity") => (
            "antigravity",
            "Antigravity 会话离线，当前未建立托管连接；可恢复会话或发送消息自动接管",
        ),
        Some("grok") => (
            "grok",
            "Grok Build 会话离线；可恢复会话或发送消息建立托管连接",
        ),
        Some("claude") => (
            "claude",
            "Claude Code 会话离线；可恢复会话或发送消息建立托管连接",
        ),
        _ => ("codex", "共享 Codex 会话离线"),
    }
}

impl Storage {
    // -------------------- Rooms --------------------

    pub async fn list_rooms(&self) -> Result<Vec<Room>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at
                     FROM rooms WHERE is_deleted = 0 ORDER BY rowid ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(room_from_sqlite).collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at
                     FROM rooms WHERE NOT is_deleted ORDER BY insertion_order ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(room_from_pg).collect())
            }
        }
    }

    pub async fn find_room(&self, room_id: &str) -> Result<Option<Room>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at
                     FROM rooms WHERE id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(room_from_sqlite))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at
                     FROM rooms WHERE id = $1 AND NOT is_deleted",
                )
                .bind(room_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(room_from_pg))
            }
        }
    }

    pub async fn get_room(&self, room_id: &str) -> Result<Room, DomainError> {
        self.find_room(room_id)
            .await?
            .ok_or_else(|| DomainError::not_found("room_not_found", "聊天室不存在"))
    }

    pub async fn insert_room(&self, room: &Room) -> Result<(), DomainError> {
        let created_at = room.created_at.unwrap_or_else(Utc::now);
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&room.id)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.name)
                .bind(&room.description)
                .bind(format_ts(created_at))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_workspace_pg(&mut tx, &room.workspace_path).await?;
                sqlx::query(
                    "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, false)",
                )
                .bind(&room.id)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.name)
                .bind(&room.description)
                .bind(created_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    /// Atomically create a room, its default channel, its fixed human member, and initial
    /// `room` + `member` events in a single database transaction (acquiring the PostgreSQL
    /// workspace advisory lock and checking collisions against active rooms and worktree channels).
    pub async fn create_room_atomic(
        &self,
        room: &Room,
        default_channel: &Channel,
        human_member: &Member,
        workspace_identity: &str,
    ) -> Result<(), DomainError> {
        human_member.validate()?;
        let created_at = room.created_at.unwrap_or_else(Utc::now);
        let ch_created_at = default_channel.created_at.unwrap_or(created_at);
        let target_id = workspace_path_identity(workspace_identity);

        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let existing_rooms: Vec<String> =
                    sqlx::query_scalar("SELECT workspace_path FROM rooms WHERE is_deleted = 0")
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                let existing_wts: Vec<String> = sqlx::query_scalar(
                    "SELECT worktree_path FROM channels
                     WHERE is_deleted = 0 AND workspace_kind = 'worktree' AND worktree_path IS NOT NULL",
                )
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if existing_rooms
                    .iter()
                    .chain(existing_wts.iter())
                    .any(|p| workspace_path_identity(p) == target_id)
                {
                    return Err(DomainError::conflict(
                        "workspace_room_exists",
                        "该路径已有聊天室，请直接打开",
                    ));
                }

                let ts = format_ts(created_at);
                let ch_ts = format_ts(ch_created_at);
                sqlx::query(
                    "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&room.id)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.name)
                .bind(&room.description)
                .bind(&ts)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    let mapped = map_sqlx_error(e);
                    if mapped.code == "resource_conflict" {
                        DomainError::conflict(
                            "workspace_room_exists",
                            "该路径已有聊天室，请直接打开",
                        )
                    } else {
                        mapped
                    }
                })?;

                let worktree_path = if default_channel.workspace_kind == WorkspaceKind::Worktree {
                    Some(default_channel.working_path.as_str())
                } else {
                    None
                };
                sqlx::query(
                    "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&default_channel.id)
                .bind(&default_channel.room_id)
                .bind(&default_channel.name)
                .bind(&default_channel.description)
                .bind(worktree_path)
                .bind(i64::from(default_channel.is_default))
                .bind(default_channel.status.as_str())
                .bind(default_channel.workspace_kind.as_str())
                .bind(&default_channel.branch)
                .bind(&default_channel.base_branch)
                .bind(&default_channel.base_commit)
                .bind(&ch_ts)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&human_member.id)
                .bind(&room.id)
                .bind(&default_channel.id)
                .bind(&human_member.session_id)
                .bind(&human_member.group_id)
                .bind(&human_member.name)
                .bind(human_member.kind.as_str())
                .bind(&human_member.initials)
                .bind(human_member.presence.as_str())
                .bind(&human_member.activity)
                .bind(&human_member.activity_source)
                .bind(human_member.observed_at.map(format_ts))
                .bind(human_member.hosting_mode.as_str())
                .bind(human_member.last_external_seen_at.map(format_ts))
                .bind(&ts)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, 'room', ?, NULL, ?)",
                )
                .bind(&room.id)
                .bind(&default_channel.id)
                .bind(&room.id)
                .bind(&ts)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, 'member', ?, NULL, ?)",
                )
                .bind(&room.id)
                .bind(&default_channel.id)
                .bind(&human_member.id)
                .bind(&ts)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_workspace_pg(&mut tx, workspace_identity).await?;

                let existing_rooms: Vec<String> =
                    sqlx::query_scalar("SELECT workspace_path FROM rooms WHERE NOT is_deleted")
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                let existing_wts: Vec<String> = sqlx::query_scalar(
                    "SELECT worktree_path FROM channels
                     WHERE NOT is_deleted AND workspace_kind = 'worktree' AND worktree_path IS NOT NULL",
                )
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if existing_rooms
                    .iter()
                    .chain(existing_wts.iter())
                    .any(|p| workspace_path_identity(p) == target_id)
                {
                    return Err(DomainError::conflict(
                        "workspace_room_exists",
                        "该路径已有聊天室，请直接打开",
                    ));
                }

                sqlx::query(
                    "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, false)",
                )
                .bind(&room.id)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.name)
                .bind(&room.description)
                .bind(created_at)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    let mapped = map_sqlx_error(e);
                    if mapped.code == "resource_conflict" {
                        DomainError::conflict(
                            "workspace_room_exists",
                            "该路径已有聊天室，请直接打开",
                        )
                    } else {
                        mapped
                    }
                })?;

                let worktree_path = if default_channel.workspace_kind == WorkspaceKind::Worktree {
                    Some(default_channel.working_path.as_str())
                } else {
                    None
                };
                sqlx::query(
                    "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, false)",
                )
                .bind(&default_channel.id)
                .bind(&default_channel.room_id)
                .bind(&default_channel.name)
                .bind(&default_channel.description)
                .bind(worktree_path)
                .bind(default_channel.is_default)
                .bind(default_channel.status.as_str())
                .bind(default_channel.workspace_kind.as_str())
                .bind(&default_channel.branch)
                .bind(&default_channel.base_branch)
                .bind(&default_channel.base_commit)
                .bind(ch_created_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, false)",
                )
                .bind(&human_member.id)
                .bind(&room.id)
                .bind(&default_channel.id)
                .bind(&human_member.session_id)
                .bind(&human_member.group_id)
                .bind(&human_member.name)
                .bind(human_member.kind.as_str())
                .bind(&human_member.initials)
                .bind(human_member.presence.as_str())
                .bind(&human_member.activity)
                .bind(&human_member.activity_source)
                .bind(human_member.observed_at)
                .bind(human_member.hosting_mode.as_str())
                .bind(human_member.last_external_seen_at)
                .bind(created_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, 'room', $3, NULL, $4)",
                )
                .bind(&room.id)
                .bind(&default_channel.id)
                .bind(&room.id)
                .bind(created_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, 'member', $3, NULL, $4)",
                )
                .bind(&room.id)
                .bind(&default_channel.id)
                .bind(&human_member.id)
                .bind(created_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        self.notify_channel_event(&default_channel.id);
        Ok(())
    }

    /// Atomically update a room (locking workspace & room on PostgreSQL, checking workspace
    /// collisions inside the write transaction, and emitting a `'room'` event on the default channel).
    pub async fn update_room_atomic(
        &self,
        room: &Room,
        workspace_identity: Option<&str>,
    ) -> Result<(), DomainError> {
        let now = Utc::now();
        let target_id = workspace_identity.map(workspace_path_identity);
        let (affected, notified_channel) = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                if let Some(ref tid) = target_id {
                    let existing_rooms: Vec<String> = sqlx::query_scalar(
                        "SELECT workspace_path FROM rooms WHERE is_deleted = 0 AND id != ?",
                    )
                    .bind(&room.id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    let existing_wts: Vec<String> = sqlx::query_scalar(
                        "SELECT worktree_path FROM channels
                         WHERE is_deleted = 0 AND workspace_kind = 'worktree' AND worktree_path IS NOT NULL",
                    )
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    if existing_rooms
                        .iter()
                        .chain(existing_wts.iter())
                        .any(|p| workspace_path_identity(p) == *tid)
                    {
                        return Err(DomainError::conflict(
                            "workspace_room_exists",
                            "该路径已有聊天室，请直接打开",
                        ));
                    }
                }
                let ts = format_ts(now);
                let affected = sqlx::query(
                    "UPDATE rooms SET name = ?, workspace_path = ?, raw_workspace_path = ?, description = ?, updated_at = ?
                     WHERE id = ? AND is_deleted = 0",
                )
                .bind(&room.name)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.description)
                .bind(&ts)
                .bind(&room.id)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    let mapped = map_sqlx_error(e);
                    if mapped.code == "resource_conflict" {
                        DomainError::conflict(
                            "workspace_room_exists",
                            "该路径已有聊天室，请直接打开",
                        )
                    } else {
                        mapped
                    }
                })?
                .rows_affected();
                let mut notified_channel = None;
                if affected > 0 {
                    if let Some(default_ch_id) = sqlx::query_scalar::<_, String>(
                        "SELECT id FROM channels WHERE room_id = ? AND is_default = 1 AND is_deleted = 0 LIMIT 1",
                    )
                    .bind(&room.id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    {
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES (?, ?, 'room', ?, NULL, ?)",
                        )
                        .bind(&room.id)
                        .bind(&default_ch_id)
                        .bind(&room.id)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        notified_channel = Some(default_ch_id);
                    }
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                (affected, notified_channel)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                if let Some(ws_id) = workspace_identity {
                    lock_workspace_pg(&mut tx, ws_id).await?;
                }
                lock_room_pg(&mut tx, &room.id).await?;
                if let Some(ref tid) = target_id {
                    let existing_rooms: Vec<String> = sqlx::query_scalar(
                        "SELECT workspace_path FROM rooms WHERE NOT is_deleted AND id != $1",
                    )
                    .bind(&room.id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    let existing_wts: Vec<String> = sqlx::query_scalar(
                        "SELECT worktree_path FROM channels
                         WHERE NOT is_deleted AND workspace_kind = 'worktree' AND worktree_path IS NOT NULL",
                    )
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    if existing_rooms
                        .iter()
                        .chain(existing_wts.iter())
                        .any(|p| workspace_path_identity(p) == *tid)
                    {
                        return Err(DomainError::conflict(
                            "workspace_room_exists",
                            "该路径已有聊天室，请直接打开",
                        ));
                    }
                }
                let affected = sqlx::query(
                    "UPDATE rooms SET name = $1, workspace_path = $2, raw_workspace_path = $3, description = $4, updated_at = $5
                     WHERE id = $6 AND NOT is_deleted",
                )
                .bind(&room.name)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.description)
                .bind(now)
                .bind(&room.id)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    let mapped = map_sqlx_error(e);
                    if mapped.code == "resource_conflict" {
                        DomainError::conflict(
                            "workspace_room_exists",
                            "该路径已有聊天室，请直接打开",
                        )
                    } else {
                        mapped
                    }
                })?
                .rows_affected();
                let mut notified_channel = None;
                if affected > 0 {
                    if let Some(default_ch_id) = sqlx::query_scalar::<_, String>(
                        "SELECT id FROM channels WHERE room_id = $1 AND is_default AND NOT is_deleted LIMIT 1",
                    )
                    .bind(&room.id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    {
                        lock_channel_pg(&mut tx, &room.id, &default_ch_id).await?;
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'room', $3, NULL, $4)",
                        )
                        .bind(&room.id)
                        .bind(&default_ch_id)
                        .bind(&room.id)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        notified_channel = Some(default_ch_id);
                    }
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                (affected, notified_channel)
            }
        };
        if affected == 0 {
            return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
        }
        if let Some(ch_id) = notified_channel {
            self.notify_channel_event(&ch_id);
        }
        Ok(())
    }

    pub async fn update_room(&self, room: &Room) -> Result<(), DomainError> {
        let now = Utc::now();
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let affected = sqlx::query(
                    "UPDATE rooms SET name = ?, workspace_path = ?, raw_workspace_path = ?, description = ?, updated_at = ?
                     WHERE id = ? AND is_deleted = 0",
                )
                .bind(&room.name)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.description)
                .bind(format_ts(now))
                .bind(&room.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, &room.id).await?;
                let affected = sqlx::query(
                    "UPDATE rooms SET name = $1, workspace_path = $2, raw_workspace_path = $3, description = $4, updated_at = $5
                     WHERE id = $6 AND NOT is_deleted",
                )
                .bind(&room.name)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.description)
                .bind(now)
                .bind(&room.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
        };
        if affected == 0 {
            return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
        }
        Ok(())
    }

    pub async fn delete_room(
        &self,
        room_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let affected = sqlx::query(
                    "UPDATE rooms SET is_deleted = 1, deleted_at = ?, updated_at = ? WHERE id = ? AND is_deleted = 0",
                )
                .bind(format_ts(deleted_at))
                .bind(format_ts(deleted_at))
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_room_channels_pg(&mut tx, room_id).await?;
                let affected = sqlx::query(
                    "UPDATE rooms SET is_deleted = true, deleted_at = $1, updated_at = $1 WHERE id = $2 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
        };
        if affected == 0 {
            return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
        }
        Ok(())
    }

    // -------------------- Channels --------------------

    pub async fn list_channels(
        &self,
        room_id: &str,
        status: Option<&str>,
    ) -> Result<Vec<Channel>, DomainError> {
        let page = self
            .list_channels_filtered(
                room_id,
                &ChannelListFilter {
                    status,
                    keyword: None,
                    limit: None,
                    offset: None,
                },
            )
            .await?;
        Ok(page.channels)
    }

    /// List channels in `room_id` with SQL-pushed `status`, case-insensitive `keyword`,
    /// `limit`, and `offset` filtering, returning both the page and exact matched `total`.
    pub async fn list_channels_filtered(
        &self,
        room_id: &str,
        filter: &ChannelListFilter<'_>,
    ) -> Result<ChannelListPage, DomainError> {
        let filter_status = filter.status.filter(|&s| s != "all");
        let keyword_like = filter
            .keyword
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|kw| format!("%{}%", escape_like(&kw.to_lowercase())));
        let offset = filter.offset.unwrap_or(0).max(0);
        let limit = filter.limit.map(|l| l.max(0));
        let needs_pagination = limit.is_some() || offset > 0;

        let order_by = match filter_status {
            Some("archived") => "archived_at DESC, id DESC",
            Some(_) => "is_default DESC, created_at ASC, id ASC",
            None => {
                "CASE WHEN status = 'active' THEN 0 ELSE 1 END ASC, \
                 is_default DESC, \
                 CASE WHEN status = 'active' THEN created_at ELSE NULL END ASC, \
                 CASE WHEN status = 'archived' THEN archived_at ELSE NULL END DESC, \
                 CASE WHEN status = 'active' THEN id ELSE NULL END ASC, \
                 id DESC"
            }
        };

        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut clauses = vec!["room_id = ?".to_string(), "is_deleted = 0".to_string()];
                let mut text_binds: Vec<String> = vec![room_id.to_string()];
                if let Some(st) = filter_status {
                    clauses.push("status = ?".to_string());
                    text_binds.push(st.to_string());
                }
                if let Some(ref like_pat) = keyword_like {
                    clauses.push("LOWER(name) LIKE ? ESCAPE '\\'".to_string());
                    text_binds.push(like_pat.clone());
                }
                let where_sql = clauses.join(" AND ");

                let total_opt = if needs_pagination {
                    let count_sql = format!("SELECT COUNT(*) FROM channels WHERE {where_sql}");
                    let mut cq = sqlx::query_scalar::<_, i64>(&count_sql);
                    for b in &text_binds {
                        cq = cq.bind(b);
                    }
                    let total = cq.fetch_one(p).await.map_err(map_sqlx_error)? as usize;
                    if total == 0 || offset as usize >= total || limit == Some(0) {
                        return Ok(ChannelListPage {
                            channels: Vec::new(),
                            total,
                        });
                    }
                    Some(total)
                } else {
                    None
                };

                let mut sql = format!(
                    "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                     FROM channels WHERE {where_sql} ORDER BY {order_by}"
                );
                if limit.is_some() || offset > 0 {
                    sql.push_str(" LIMIT ? OFFSET ?");
                }
                let mut q = sqlx::query(&sql);
                for b in &text_binds {
                    q = q.bind(b);
                }
                if let Some(lim) = limit {
                    q = q.bind(lim).bind(offset);
                } else if offset > 0 {
                    q = q.bind(-1_i64).bind(offset);
                }
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                let channels: Vec<Channel> = rows.iter().map(channel_from_sqlite).collect();
                let total = total_opt.unwrap_or(channels.len());
                Ok(ChannelListPage { channels, total })
            }
            PoolRef::Postgres(p) => {
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut clauses = vec![
                    format!("room_id = {}", next_param()),
                    "NOT is_deleted".to_string(),
                ];
                let mut text_binds: Vec<String> = vec![room_id.to_string()];
                if let Some(st) = filter_status {
                    clauses.push(format!("status = {}", next_param()));
                    text_binds.push(st.to_string());
                }
                if let Some(ref like_pat) = keyword_like {
                    clauses.push(format!("LOWER(name) LIKE {} ESCAPE '\\'", next_param()));
                    text_binds.push(like_pat.clone());
                }
                let where_sql = clauses.join(" AND ");

                let total_opt = if needs_pagination {
                    let count_sql =
                        format!("SELECT COUNT(*)::BIGINT FROM channels WHERE {where_sql}");
                    let mut cq = sqlx::query_scalar::<_, i64>(&count_sql);
                    for b in &text_binds {
                        cq = cq.bind(b);
                    }
                    let total = cq.fetch_one(p).await.map_err(map_sqlx_error)? as usize;
                    if total == 0 || offset as usize >= total || limit == Some(0) {
                        return Ok(ChannelListPage {
                            channels: Vec::new(),
                            total,
                        });
                    }
                    Some(total)
                } else {
                    None
                };

                let mut sql = format!(
                    "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                     FROM channels WHERE {where_sql} ORDER BY {order_by}"
                );
                if limit.is_some() {
                    sql.push_str(&format!(" LIMIT {}", next_param()));
                }
                if offset > 0 {
                    sql.push_str(&format!(" OFFSET {}", next_param()));
                }
                let mut q = sqlx::query(&sql);
                for b in &text_binds {
                    q = q.bind(b);
                }
                if let Some(lim) = limit {
                    q = q.bind(lim);
                }
                if offset > 0 {
                    q = q.bind(offset);
                }
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                let channels: Vec<Channel> = rows.iter().map(channel_from_pg).collect();
                let total = total_opt.unwrap_or(channels.len());
                Ok(ChannelListPage { channels, total })
            }
        }
    }

    pub async fn find_channel(&self, channel_id: &str) -> Result<Option<Channel>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT c.id, c.room_id, c.name, c.description, c.worktree_path, c.is_default, c.status, c.workspace_kind, c.branch, c.base_branch, c.base_commit, c.created_at, c.archived_at
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id AND r.is_deleted = 0
                     WHERE c.id = ? AND c.is_deleted = 0",
                )
                .bind(channel_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(channel_from_sqlite))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT c.id, c.room_id, c.name, c.description, c.worktree_path, c.is_default, c.status, c.workspace_kind, c.branch, c.base_branch, c.base_commit, c.created_at, c.archived_at
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id AND NOT r.is_deleted
                     WHERE c.id = $1 AND NOT c.is_deleted",
                )
                .bind(channel_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(channel_from_pg))
            }
        }
    }

    pub async fn get_channel(&self, channel_id: &str) -> Result<Channel, DomainError> {
        self.find_channel(channel_id)
            .await?
            .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))
    }

    pub async fn insert_channel(&self, channel: &Channel) -> Result<(), DomainError> {
        let created_at = channel.created_at.unwrap_or_else(Utc::now);
        let worktree_path = if channel.workspace_kind == WorkspaceKind::Worktree {
            Some(channel.working_path.as_str())
        } else {
            None
        };
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&channel.id)
                .bind(&channel.room_id)
                .bind(&channel.name)
                .bind(&channel.description)
                .bind(worktree_path)
                .bind(i64::from(channel.is_default))
                .bind(channel.status.as_str())
                .bind(channel.workspace_kind.as_str())
                .bind(&channel.branch)
                .bind(&channel.base_branch)
                .bind(&channel.base_commit)
                .bind(format_ts(created_at))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, &channel.room_id).await?;
                sqlx::query(
                    "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, false)",
                )
                .bind(&channel.id)
                .bind(&channel.room_id)
                .bind(&channel.name)
                .bind(&channel.description)
                .bind(worktree_path)
                .bind(channel.is_default)
                .bind(channel.status.as_str())
                .bind(channel.workspace_kind.as_str())
                .bind(&channel.branch)
                .bind(&channel.base_branch)
                .bind(&channel.base_commit)
                .bind(created_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    pub async fn update_channel(&self, channel: &Channel) -> Result<(), DomainError> {
        let now = Utc::now();
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let affected = sqlx::query(
                    "UPDATE channels SET name = ?, description = ?, status = ?, archived_at = ?, updated_at = ?
                     WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&channel.name)
                .bind(&channel.description)
                .bind(channel.status.as_str())
                .bind(channel.archived_at.map(format_ts))
                .bind(format_ts(now))
                .bind(&channel.room_id)
                .bind(&channel.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, &channel.room_id).await?;
                lock_channel_pg(&mut tx, &channel.room_id, &channel.id).await?;
                let affected = sqlx::query(
                    "UPDATE channels SET name = $1, description = $2, status = $3, archived_at = $4, updated_at = $5
                     WHERE room_id = $6 AND id = $7 AND NOT is_deleted",
                )
                .bind(&channel.name)
                .bind(&channel.description)
                .bind(channel.status.as_str())
                .bind(channel.archived_at)
                .bind(now)
                .bind(&channel.room_id)
                .bind(&channel.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
        };
        if affected == 0 {
            return Err(DomainError::not_found("channel_not_found", "频道不存在"));
        }
        Ok(())
    }

    pub async fn delete_channel(
        &self,
        room_id: &str,
        channel_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let affected = sqlx::query(
                    "UPDATE channels SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(format_ts(deleted_at))
                .bind(format_ts(deleted_at))
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let affected = sqlx::query(
                    "UPDATE channels SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
        };
        if affected == 0 {
            return Err(DomainError::not_found("channel_not_found", "频道不存在"));
        }
        Ok(())
    }

    // -------------------- Sessions --------------------

    pub async fn upsert_session(
        &self,
        room_id: &str,
        session: &Session,
    ) -> Result<(), DomainError> {
        let now = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "INSERT INTO sessions (id, room_id, name, provider, runtime, presence, model, reasoning_effort, observed_at, created_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT(room_id, id) DO UPDATE SET
                       name = excluded.name,
                       provider = excluded.provider,
                       runtime = excluded.runtime,
                       presence = excluded.presence,
                       model = excluded.model,
                       reasoning_effort = COALESCE(excluded.reasoning_effort, sessions.reasoning_effort),
                       observed_at = excluded.observed_at,
                       updated_at = ?",
                )
                .bind(&session.id)
                .bind(room_id)
                .bind(&session.name)
                .bind(&session.provider)
                .bind(&session.runtime)
                .bind(session.presence.as_str())
                .bind(&session.model)
                .bind(&session.reasoning_effort)
                .bind(session.observed_at.map(format_ts))
                .bind(format_ts(now))
                .bind(format_ts(now))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                sqlx::query(
                    "INSERT INTO sessions (id, room_id, name, provider, runtime, presence, model, reasoning_effort, observed_at, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                     ON CONFLICT(room_id, id) DO UPDATE SET
                       name = excluded.name,
                       provider = excluded.provider,
                       runtime = excluded.runtime,
                       presence = excluded.presence,
                       model = excluded.model,
                       reasoning_effort = COALESCE(excluded.reasoning_effort, sessions.reasoning_effort),
                       observed_at = excluded.observed_at,
                       updated_at = $10",
                )
                .bind(&session.id)
                .bind(room_id)
                .bind(&session.name)
                .bind(&session.provider)
                .bind(&session.runtime)
                .bind(session.presence.as_str())
                .bind(&session.model)
                .bind(&session.reasoning_effort)
                .bind(session.observed_at)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    pub async fn list_sessions(&self, room_id: &str) -> Result<Vec<Session>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, provider, runtime, presence, model, reasoning_effort, observed_at
                     FROM sessions WHERE room_id = ? ORDER BY rowid ASC",
                )
                .bind(room_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(session_from_sqlite).collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, provider, runtime, presence, model, reasoning_effort, observed_at
                     FROM sessions WHERE room_id = $1 ORDER BY insertion_order ASC",
                )
                .bind(room_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(session_from_pg).collect())
            }
        }
    }

    /// List only sessions referenced by members of `channel_id` (matching Python `list_sessions(room_id, channel_id)`).
    pub async fn list_channel_sessions(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Vec<Session>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT s.id, s.name, s.provider, s.runtime, s.presence, s.model, s.reasoning_effort, s.observed_at
                     FROM sessions s
                     WHERE s.room_id = ?
                       AND EXISTS (
                           SELECT 1 FROM members m
                           WHERE m.room_id = s.room_id AND m.channel_id = ? AND m.session_id = s.id
                       )
                     ORDER BY s.rowid ASC",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(session_from_sqlite).collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT s.id, s.name, s.provider, s.runtime, s.presence, s.model, s.reasoning_effort, s.observed_at
                     FROM sessions s
                     WHERE s.room_id = $1
                       AND EXISTS (
                           SELECT 1 FROM members m
                           WHERE m.room_id = s.room_id AND m.channel_id = $2 AND m.session_id = s.id
                       )
                     ORDER BY s.insertion_order ASC",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(session_from_pg).collect())
            }
        }
    }

    pub async fn find_session(
        &self,
        room_id: &str,
        session_id: &str,
    ) -> Result<Option<Session>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, name, provider, runtime, presence, model, reasoning_effort, observed_at
                     FROM sessions WHERE room_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(session_from_sqlite))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, name, provider, runtime, presence, model, reasoning_effort, observed_at
                     FROM sessions WHERE room_id = $1 AND id = $2",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(session_from_pg))
            }
        }
    }

    // -------------------- Member Groups --------------------

    pub async fn list_member_groups(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Vec<MemberGroup>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT id, room_id, channel_id, name, parent_group_id, deleted_at
                     FROM member_groups WHERE room_id = ? AND channel_id = ? AND is_deleted = 0
                     ORDER BY rowid ASC",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(group_from_sqlite).collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT id, room_id, channel_id, name, parent_group_id, deleted_at
                     FROM member_groups WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted
                     ORDER BY insertion_order ASC",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(group_from_pg).collect())
            }
        }
    }

    pub async fn insert_member_group(&self, group: &MemberGroup) -> Result<(), DomainError> {
        let now = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "INSERT INTO member_groups (id, room_id, channel_id, name, parent_group_id, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&group.id)
                .bind(&group.room_id)
                .bind(&group.channel_id)
                .bind(&group.name)
                .bind(&group.parent_group_id)
                .bind(format_ts(now))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, 'room', ?, NULL, ?)",
                )
                .bind(&group.room_id)
                .bind(&group.channel_id)
                .bind(&group.room_id)
                .bind(format_ts(now))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, &group.room_id, &group.channel_id).await?;
                sqlx::query(
                    "INSERT INTO member_groups (id, room_id, channel_id, name, parent_group_id, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, false)",
                )
                .bind(&group.id)
                .bind(&group.room_id)
                .bind(&group.channel_id)
                .bind(&group.name)
                .bind(&group.parent_group_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, 'room', $3, NULL, $4)",
                )
                .bind(&group.room_id)
                .bind(&group.channel_id)
                .bind(&group.room_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        self.notify_channel_event(&group.channel_id);
        Ok(())
    }

    pub async fn update_member_group(&self, group: &MemberGroup) -> Result<(), DomainError> {
        let now = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "UPDATE member_groups SET name = ?, parent_group_id = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&group.name)
                .bind(&group.parent_group_id)
                .bind(format_ts(now))
                .bind(&group.room_id)
                .bind(&group.channel_id)
                .bind(&group.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, 'room', ?, NULL, ?)",
                )
                .bind(&group.room_id)
                .bind(&group.channel_id)
                .bind(&group.room_id)
                .bind(format_ts(now))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, &group.room_id, &group.channel_id).await?;
                sqlx::query(
                    "UPDATE member_groups SET name = $1, parent_group_id = $2, updated_at = $3
                     WHERE room_id = $4 AND channel_id = $5 AND id = $6 AND NOT is_deleted",
                )
                .bind(&group.name)
                .bind(&group.parent_group_id)
                .bind(now)
                .bind(&group.room_id)
                .bind(&group.channel_id)
                .bind(&group.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, 'room', $3, NULL, $4)",
                )
                .bind(&group.room_id)
                .bind(&group.channel_id)
                .bind(&group.room_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        self.notify_channel_event(&group.channel_id);
        Ok(())
    }

    pub async fn delete_member_group(
        &self,
        room_id: &str,
        channel_id: &str,
        group_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "UPDATE member_groups SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(format_ts(deleted_at))
                .bind(format_ts(deleted_at))
                .bind(room_id)
                .bind(channel_id)
                .bind(group_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                sqlx::query(
                    "UPDATE member_groups SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(group_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    // -------------------- Members --------------------

    pub async fn list_members(
        &self,
        room_id: &str,
        channel_id: &str,
        include_deleted: bool,
    ) -> Result<Vec<Member>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let sql = if include_deleted {
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members WHERE room_id = ? AND channel_id = ? ORDER BY (session_id IS NULL), rowid ASC"
                } else {
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members WHERE room_id = ? AND channel_id = ? AND is_deleted = 0 ORDER BY (session_id IS NULL), rowid ASC"
                };
                let rows = sqlx::query(sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(member_from_sqlite).collect())
            }
            PoolRef::Postgres(p) => {
                let sql = if include_deleted {
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members WHERE room_id = $1 AND channel_id = $2 ORDER BY (session_id IS NULL), insertion_order ASC"
                } else {
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted ORDER BY (session_id IS NULL), insertion_order ASC"
                };
                let rows = sqlx::query(sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(member_from_pg).collect())
            }
        }
    }

    pub async fn find_member(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
    ) -> Result<Option<Member>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(member_from_sqlite))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(member_from_pg))
            }
        }
    }

    pub async fn insert_member(
        &self,
        room_id: &str,
        channel_id: &str,
        member: &Member,
    ) -> Result<(), DomainError> {
        member.validate()?;
        let now = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&member.id)
                .bind(room_id)
                .bind(channel_id)
                .bind(&member.session_id)
                .bind(&member.group_id)
                .bind(&member.name)
                .bind(member.kind.as_str())
                .bind(&member.initials)
                .bind(member.presence.as_str())
                .bind(&member.activity)
                .bind(&member.activity_source)
                .bind(member.observed_at.map(format_ts))
                .bind(member.hosting_mode.as_str())
                .bind(member.last_external_seen_at.map(format_ts))
                .bind(format_ts(now))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                sqlx::query(
                    "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, false)",
                )
                .bind(&member.id)
                .bind(room_id)
                .bind(channel_id)
                .bind(&member.session_id)
                .bind(&member.group_id)
                .bind(&member.name)
                .bind(member.kind.as_str())
                .bind(&member.initials)
                .bind(member.presence.as_str())
                .bind(&member.activity)
                .bind(&member.activity_source)
                .bind(member.observed_at)
                .bind(member.hosting_mode.as_str())
                .bind(member.last_external_seen_at)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    pub async fn update_member(
        &self,
        room_id: &str,
        channel_id: &str,
        member: &Member,
    ) -> Result<(), DomainError> {
        member.validate()?;
        let now = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "UPDATE members SET session_id = ?, group_id = ?, name = ?, initials = ?, presence = ?, activity = ?, activity_source = ?, observed_at = ?, hosting_mode = ?, last_external_seen_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&member.session_id)
                .bind(&member.group_id)
                .bind(&member.name)
                .bind(&member.initials)
                .bind(member.presence.as_str())
                .bind(&member.activity)
                .bind(&member.activity_source)
                .bind(member.observed_at.map(format_ts))
                .bind(member.hosting_mode.as_str())
                .bind(member.last_external_seen_at.map(format_ts))
                .bind(format_ts(now))
                .bind(room_id)
                .bind(channel_id)
                .bind(&member.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                sqlx::query(
                    "UPDATE members SET session_id = $1, group_id = $2, name = $3, initials = $4, presence = $5, activity = $6, activity_source = $7, observed_at = $8, hosting_mode = $9, last_external_seen_at = $10, updated_at = $11
                     WHERE room_id = $12 AND channel_id = $13 AND id = $14 AND NOT is_deleted",
                )
                .bind(&member.session_id)
                .bind(&member.group_id)
                .bind(&member.name)
                .bind(&member.initials)
                .bind(member.presence.as_str())
                .bind(&member.activity)
                .bind(&member.activity_source)
                .bind(member.observed_at)
                .bind(member.hosting_mode.as_str())
                .bind(member.last_external_seen_at)
                .bind(now)
                .bind(room_id)
                .bind(channel_id)
                .bind(&member.id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    pub async fn delete_member(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "UPDATE members SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(format_ts(deleted_at))
                .bind(format_ts(deleted_at))
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                sqlx::query(
                    "UPDATE members SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    // -------------------- Worktree, Deletion, Session Binding & Clear Ops --------------------

    /// List every active room workspace path and non-deleted worktree channel path.
    pub async fn list_all_workspace_paths(&self) -> Result<Vec<String>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut paths: Vec<String> =
                    sqlx::query_scalar("SELECT workspace_path FROM rooms WHERE is_deleted = 0")
                        .fetch_all(p)
                        .await
                        .map_err(map_sqlx_error)?;
                let wt_paths: Vec<String> = sqlx::query_scalar(
                    "SELECT worktree_path FROM channels
                     WHERE is_deleted = 0 AND workspace_kind = 'worktree' AND worktree_path IS NOT NULL",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                paths.extend(wt_paths);
                Ok(paths)
            }
            PoolRef::Postgres(p) => {
                let mut paths: Vec<String> =
                    sqlx::query_scalar("SELECT workspace_path FROM rooms WHERE NOT is_deleted")
                        .fetch_all(p)
                        .await
                        .map_err(map_sqlx_error)?;
                let wt_paths: Vec<String> = sqlx::query_scalar(
                    "SELECT worktree_path FROM channels
                     WHERE NOT is_deleted AND workspace_kind = 'worktree' AND worktree_path IS NOT NULL",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                paths.extend(wt_paths);
                Ok(paths)
            }
        }
    }

    /// Check if a channel row `(room_id, channel_id)` exists (including soft-deleted rows).
    pub async fn channel_exists_any(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<bool, DomainError> {
        let found: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => {
                sqlx::query_scalar("SELECT 1 FROM channels WHERE room_id = ? AND id = ? LIMIT 1")
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_optional(p)
                    .await
                    .map_err(map_sqlx_error)?
            }
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT 1::bigint FROM channels WHERE room_id = $1 AND id = $2 LIMIT 1",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(found.is_some())
    }

    /// Return deduplicated session IDs bound to non-deleted agent members in a channel.
    pub async fn list_active_channel_session_ids(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Vec<String>, DomainError> {
        let rows: Vec<String> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT session_id FROM members
                 WHERE room_id = ? AND channel_id = ? AND kind = 'agent'
                   AND session_id IS NOT NULL AND is_deleted = 0
                 ORDER BY rowid ASC",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_all(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT session_id FROM members
                 WHERE room_id = $1 AND channel_id = $2 AND kind = 'agent'
                   AND session_id IS NOT NULL AND NOT is_deleted
                 ORDER BY insertion_order ASC",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_all(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for sid in rows {
            if !sid.trim().is_empty() && seen.insert(sid.clone()) {
                out.push(sid);
            }
        }
        Ok(out)
    }

    /// Return deduplicated session IDs bound to non-deleted `managed` agent members in a channel
    /// (excluding `external` members whose terminals must never be closed by Conflua).
    pub async fn list_active_managed_channel_session_ids(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Vec<String>, DomainError> {
        let rows: Vec<String> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT session_id FROM members
                 WHERE room_id = ? AND channel_id = ? AND kind = 'agent'
                   AND hosting_mode = 'managed'
                   AND session_id IS NOT NULL AND is_deleted = 0
                 ORDER BY rowid ASC",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_all(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT session_id FROM members
                 WHERE room_id = $1 AND channel_id = $2 AND kind = 'agent'
                   AND hosting_mode = 'managed'
                   AND session_id IS NOT NULL AND NOT is_deleted
                 ORDER BY insertion_order ASC",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_all(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for sid in rows {
            if !sid.trim().is_empty() && seen.insert(sid.clone()) {
                out.push(sid);
            }
        }
        Ok(out)
    }

    /// Check whether there are active `submitting` deliveries in a room (or specific channel).
    pub async fn has_submitting_deliveries(
        &self,
        room_id: &str,
        channel_id: Option<&str>,
    ) -> Result<bool, DomainError> {
        let found: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => match channel_id {
                Some(ch_id) => sqlx::query_scalar(
                    "SELECT 1 FROM deliveries
                     WHERE room_id = ? AND channel_id = ? AND status = 'submitting' AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(ch_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?,
                None => sqlx::query_scalar(
                    "SELECT 1 FROM deliveries
                     WHERE room_id = ? AND status = 'submitting' AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?,
            },
            PoolRef::Postgres(p) => match channel_id {
                Some(ch_id) => sqlx::query_scalar(
                    "SELECT 1::bigint FROM deliveries
                     WHERE room_id = $1 AND channel_id = $2 AND status = 'submitting' AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(ch_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?,
                None => sqlx::query_scalar(
                    "SELECT 1::bigint FROM deliveries
                     WHERE room_id = $1 AND status = 'submitting' AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?,
            },
        };
        Ok(found.is_some())
    }

    /// Return true if `session_id` is still actively bound to any non-deleted agent member
    /// in any non-deleted `active` channel of any non-deleted room.
    pub async fn has_active_session_bindings(&self, session_id: &str) -> Result<bool, DomainError> {
        let found: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT 1
                 FROM members m
                 JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                 JOIN rooms r ON r.id = m.room_id
                 WHERE LOWER(m.session_id) = LOWER(?)
                   AND m.kind = 'agent'
                   AND m.is_deleted = 0
                   AND c.is_deleted = 0
                   AND c.status = 'active'
                   AND r.is_deleted = 0
                 LIMIT 1",
            )
            .bind(session_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT 1::bigint
                 FROM members m
                 JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                 JOIN rooms r ON r.id = m.room_id
                 WHERE LOWER(m.session_id) = LOWER($1)
                   AND m.kind = 'agent'
                   AND NOT m.is_deleted
                   AND NOT c.is_deleted
                   AND c.status = 'active'
                   AND NOT r.is_deleted
                 LIMIT 1",
            )
            .bind(session_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(found.is_some())
    }

    /// Look up the stored runtime name for a session across rooms (best-effort helper).
    pub async fn find_session_runtime(
        &self,
        session_id: &str,
    ) -> Result<Option<String>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT runtime FROM sessions WHERE LOWER(id) = LOWER(?) LIMIT 1",
            )
            .bind(session_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error),
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT runtime FROM sessions WHERE LOWER(id) = LOWER($1) LIMIT 1",
            )
            .bind(session_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error),
        }
    }

    /// Record closed sessions as offline on the given channel (used after archive close),
    /// updating runtime-specific offline `activity` text & `activity_source` and emitting
    /// `member` and `session` room events matching Python `_record_closed_sessions_offline`.
    pub async fn mark_channel_sessions_offline(
        &self,
        room_id: &str,
        channel_id: &str,
        session_ids: &[String],
        observed_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        if session_ids.is_empty() {
            return Ok(());
        }
        let mut notified_channels: BTreeSet<String> = BTreeSet::new();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(observed_at);
                for sid in session_ids {
                    let member_rows = sqlx::query(
                        "SELECT id, session_id, activity_source
                         FROM members
                         WHERE room_id = ? AND channel_id = ? AND kind = 'agent'
                           AND hosting_mode = 'managed'
                           AND LOWER(session_id) = LOWER(?) AND is_deleted = 0",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(sid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    let stored_runtime: Option<String> = sqlx::query_scalar(
                        "SELECT runtime FROM sessions WHERE LOWER(id) = LOWER(?) LIMIT 1",
                    )
                    .bind(sid)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    for row in &member_rows {
                        let member_id: String = row.get("id");
                        let fallback_source: String = row.get("activity_source");
                        let (runtime_key, activity) = offline_session_activity(
                            stored_runtime.as_deref().or(Some(fallback_source.as_str())),
                        );
                        let updated = sqlx::query(
                            "UPDATE members
                             SET presence = 'offline', activity = ?, activity_source = ?, observed_at = ?, updated_at = ?
                             WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                        )
                        .bind(activity)
                        .bind(runtime_key)
                        .bind(&ts)
                        .bind(&ts)
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(&member_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                        .rows_affected();
                        if updated > 0 {
                            sqlx::query(
                                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                                 VALUES (?, ?, 'member', ?, NULL, ?)",
                            )
                            .bind(room_id)
                            .bind(channel_id)
                            .bind(&member_id)
                            .bind(&ts)
                            .execute(&mut *tx)
                            .await
                            .map_err(map_sqlx_error)?;
                            notified_channels.insert(channel_id.to_string());
                        }
                    }

                    let sess_updated = sqlx::query(
                        "UPDATE sessions
                         SET presence = 'offline', observed_at = ?, updated_at = ?
                         WHERE room_id = ? AND LOWER(id) = LOWER(?)",
                    )
                    .bind(&ts)
                    .bind(&ts)
                    .bind(room_id)
                    .bind(sid)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    .rows_affected();

                    if sess_updated > 0 {
                        let active_channels: Vec<String> = sqlx::query_scalar(
                            "SELECT DISTINCT m.channel_id
                             FROM members m
                             INNER JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                             WHERE m.room_id = ?
                               AND m.kind = 'agent'
                               AND LOWER(m.session_id) = LOWER(?)
                               AND m.is_deleted = 0
                               AND c.is_deleted = 0
                               AND c.status = 'active'",
                        )
                        .bind(room_id)
                        .bind(sid)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        let mut targets: BTreeSet<String> = active_channels.into_iter().collect();
                        targets.insert(channel_id.to_string());
                        for target_ch in &targets {
                            sqlx::query(
                                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                                 VALUES (?, ?, 'session', ?, NULL, ?)",
                            )
                            .bind(room_id)
                            .bind(target_ch)
                            .bind(sid)
                            .bind(&ts)
                            .execute(&mut *tx)
                            .await
                            .map_err(map_sqlx_error)?;
                        }
                        notified_channels.extend(targets);
                    }
                }
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                for sid in session_ids {
                    let member_rows = sqlx::query(
                        "SELECT id, session_id, activity_source
                         FROM members
                         WHERE room_id = $1 AND channel_id = $2 AND kind = 'agent'
                           AND hosting_mode = 'managed'
                           AND LOWER(session_id) = LOWER($3) AND NOT is_deleted",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(sid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    let stored_runtime: Option<String> = sqlx::query_scalar(
                        "SELECT runtime FROM sessions WHERE LOWER(id) = LOWER($1) LIMIT 1",
                    )
                    .bind(sid)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    for row in &member_rows {
                        let member_id: String = row.get("id");
                        let fallback_source: String = row.get("activity_source");
                        let (runtime_key, activity) = offline_session_activity(
                            stored_runtime.as_deref().or(Some(fallback_source.as_str())),
                        );
                        let updated = sqlx::query(
                            "UPDATE members
                             SET presence = 'offline', activity = $1, activity_source = $2, observed_at = $3, updated_at = $3
                             WHERE room_id = $4 AND channel_id = $5 AND id = $6 AND NOT is_deleted",
                        )
                        .bind(activity)
                        .bind(runtime_key)
                        .bind(observed_at)
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(&member_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                        .rows_affected();
                        if updated > 0 {
                            sqlx::query(
                                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                                 VALUES ($1, $2, 'member', $3, NULL, $4)",
                            )
                            .bind(room_id)
                            .bind(channel_id)
                            .bind(&member_id)
                            .bind(observed_at)
                            .execute(&mut *tx)
                            .await
                            .map_err(map_sqlx_error)?;
                            notified_channels.insert(channel_id.to_string());
                        }
                    }

                    let sess_updated = sqlx::query(
                        "UPDATE sessions
                         SET presence = 'offline', observed_at = $1, updated_at = $1
                         WHERE room_id = $2 AND LOWER(id) = LOWER($3)",
                    )
                    .bind(observed_at)
                    .bind(room_id)
                    .bind(sid)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    .rows_affected();

                    if sess_updated > 0 {
                        let active_channels: Vec<String> = sqlx::query_scalar(
                            "SELECT DISTINCT m.channel_id
                             FROM members m
                             INNER JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                             WHERE m.room_id = $1
                               AND m.kind = 'agent'
                               AND LOWER(m.session_id) = LOWER($2)
                               AND NOT m.is_deleted
                               AND NOT c.is_deleted
                               AND c.status = 'active'",
                        )
                        .bind(room_id)
                        .bind(sid)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        let mut targets: BTreeSet<String> = active_channels.into_iter().collect();
                        targets.insert(channel_id.to_string());
                        for target_ch in &targets {
                            sqlx::query(
                                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                                 VALUES ($1, $2, 'session', $3, NULL, $4)",
                            )
                            .bind(room_id)
                            .bind(target_ch)
                            .bind(sid)
                            .bind(observed_at)
                            .execute(&mut *tx)
                            .await
                            .map_err(map_sqlx_error)?;
                        }
                        notified_channels.extend(targets);
                    }
                }
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        self.notify_channel_events(notified_channels.iter().map(String::as_str));
        Ok(())
    }

    /// Append directory (`kind = 'room'`) events to `channel_id` and every active channel in `room_id`.
    pub async fn append_directory_events(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<(), DomainError> {
        let now = Utc::now();
        let targets = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let active_ids: Vec<String> = sqlx::query_scalar(
                    "SELECT id FROM channels WHERE room_id = ? AND is_deleted = 0 AND status = 'active'",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let mut targets: BTreeSet<String> = active_ids.into_iter().collect();
                targets.insert(channel_id.to_string());
                let ts = format_ts(now);
                for target_id in &targets {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'room', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(target_id)
                    .bind(channel_id)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                targets
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                let active_ids: Vec<String> = sqlx::query_scalar(
                    "SELECT id FROM channels WHERE room_id = $1 AND NOT is_deleted AND status = 'active'",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let mut targets: BTreeSet<String> = active_ids.into_iter().collect();
                targets.insert(channel_id.to_string());
                for target_id in &targets {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'room', $3, NULL, $4)",
                    )
                    .bind(room_id)
                    .bind(target_id)
                    .bind(channel_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                targets
            }
        };
        self.notify_channel_events(targets.iter().map(String::as_str));
        Ok(())
    }

    /// Atomically soft-delete a channel, its agent members, and pending deliveries,
    /// returning active agent session IDs (empty if the channel was already archived).
    pub async fn delete_channel_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        deleted_at: DateTime<Utc>,
        require_close_session_if_active: bool,
    ) -> Result<Vec<String>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let row = sqlx::query(
                    "SELECT is_default, status FROM channels
                     WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;

                if row.get::<i64, _>("is_default") != 0 {
                    return Err(DomainError::conflict(
                        "default_channel_required",
                        "默认频道不能单独删除",
                    ));
                }
                let status: String = row.get("status");

                let submitting: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM deliveries
                     WHERE room_id = ? AND channel_id = ? AND status = 'submitting' AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if submitting.is_some() {
                    return Err(DomainError::conflict(
                        "channel_operation_busy",
                        "频道操作正在进行",
                    ));
                }

                let mut session_ids = Vec::new();
                if status != "archived" {
                    let raw_sids: Vec<String> = sqlx::query_scalar(
                        "SELECT session_id FROM members
                         WHERE room_id = ? AND channel_id = ? AND kind = 'agent'
                           AND hosting_mode = 'managed'
                           AND session_id IS NOT NULL AND is_deleted = 0
                         ORDER BY rowid ASC",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    let mut seen = HashSet::new();
                    for sid in raw_sids {
                        if !sid.trim().is_empty() && seen.insert(sid.clone()) {
                            session_ids.push(sid);
                        }
                    }
                    if require_close_session_if_active && !session_ids.is_empty() {
                        return Err(DomainError::conflict(
                            "worktree_remove_requires_close_session",
                            "移除 Git worktree 目录前必须先关闭频道内关联会话",
                        ));
                    }
                }

                let ts = format_ts(deleted_at);
                sqlx::query(
                    "UPDATE channels SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE members SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND kind = 'agent' AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE deliveries SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND status = 'pending' AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let active_ids: Vec<String> = sqlx::query_scalar(
                    "SELECT id FROM channels WHERE room_id = ? AND is_deleted = 0 AND status = 'active'",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let mut targets: BTreeSet<String> = active_ids.into_iter().collect();
                targets.insert(channel_id.to_string());
                for target_id in &targets {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'room', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(target_id)
                    .bind(channel_id)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(targets.iter().map(String::as_str));
                Ok(session_ids)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_room_channels_pg(&mut tx, room_id).await?;

                let row = sqlx::query(
                    "SELECT is_default, status FROM channels
                     WHERE room_id = $1 AND id = $2 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;

                if row.get::<bool, _>("is_default") {
                    return Err(DomainError::conflict(
                        "default_channel_required",
                        "默认频道不能单独删除",
                    ));
                }
                let status: String = row.get("status");

                let submitting: Option<i64> = sqlx::query_scalar(
                    "SELECT 1::bigint FROM deliveries
                     WHERE room_id = $1 AND channel_id = $2 AND status = 'submitting' AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if submitting.is_some() {
                    return Err(DomainError::conflict(
                        "channel_operation_busy",
                        "频道操作正在进行",
                    ));
                }

                let mut session_ids = Vec::new();
                if status != "archived" {
                    let raw_sids: Vec<String> = sqlx::query_scalar(
                        "SELECT session_id FROM members
                         WHERE room_id = $1 AND channel_id = $2 AND kind = 'agent'
                           AND hosting_mode = 'managed'
                           AND session_id IS NOT NULL AND NOT is_deleted
                         ORDER BY insertion_order ASC",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    let mut seen = HashSet::new();
                    for sid in raw_sids {
                        if !sid.trim().is_empty() && seen.insert(sid.clone()) {
                            session_ids.push(sid);
                        }
                    }
                    if require_close_session_if_active && !session_ids.is_empty() {
                        return Err(DomainError::conflict(
                            "worktree_remove_requires_close_session",
                            "移除 Git worktree 目录前必须先关闭频道内关联会话",
                        ));
                    }
                }

                sqlx::query(
                    "UPDATE channels SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE members SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND kind = 'agent' AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE deliveries SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND status = 'pending' AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let active_ids: Vec<String> = sqlx::query_scalar(
                    "SELECT id FROM channels WHERE room_id = $1 AND NOT is_deleted AND status = 'active'",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let mut targets: BTreeSet<String> = active_ids.into_iter().collect();
                targets.insert(channel_id.to_string());
                for target_id in &targets {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'room', $3, NULL, $4)",
                    )
                    .bind(room_id)
                    .bind(target_id)
                    .bind(channel_id)
                    .bind(deleted_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(targets.iter().map(String::as_str));
                Ok(session_ids)
            }
        }
    }

    /// Atomically soft-delete a room, its channels, agent members, and pending deliveries,
    /// returning active agent session IDs across all active channels in the room.
    pub async fn delete_room_atomic(
        &self,
        room_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<Vec<String>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM rooms WHERE id = ? AND is_deleted = 0 LIMIT 1",
                )
                .bind(room_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if exists.is_none() {
                    return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
                }

                let submitting: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM deliveries
                     WHERE room_id = ? AND status = 'submitting' AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if submitting.is_some() {
                    return Err(DomainError::conflict(
                        "channel_operation_busy",
                        "聊天室操作正在进行",
                    ));
                }

                let raw_sids: Vec<String> = sqlx::query_scalar(
                    "SELECT m.session_id
                     FROM members m
                     JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                     WHERE m.room_id = ?
                       AND m.kind = 'agent'
                       AND m.hosting_mode = 'managed'
                       AND m.session_id IS NOT NULL
                       AND m.is_deleted = 0
                       AND c.is_deleted = 0
                       AND c.status = 'active'
                     ORDER BY m.rowid ASC",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let mut seen = HashSet::new();
                let mut session_ids = Vec::new();
                for sid in raw_sids {
                    if !sid.trim().is_empty() && seen.insert(sid.clone()) {
                        session_ids.push(sid);
                    }
                }

                let ts = format_ts(deleted_at);
                sqlx::query(
                    "UPDATE rooms SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE channels SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE members SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND kind = 'agent' AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE deliveries SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND status = 'pending' AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(session_ids)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_room_channels_pg(&mut tx, room_id).await?;

                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1::bigint FROM rooms WHERE id = $1 AND NOT is_deleted LIMIT 1",
                )
                .bind(room_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if exists.is_none() {
                    return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
                }

                let submitting: Option<i64> = sqlx::query_scalar(
                    "SELECT 1::bigint FROM deliveries
                     WHERE room_id = $1 AND status = 'submitting' AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if submitting.is_some() {
                    return Err(DomainError::conflict(
                        "channel_operation_busy",
                        "聊天室操作正在进行",
                    ));
                }

                let raw_sids: Vec<String> = sqlx::query_scalar(
                    "SELECT m.session_id
                     FROM members m
                     JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                     WHERE m.room_id = $1
                       AND m.kind = 'agent'
                       AND m.hosting_mode = 'managed'
                       AND m.session_id IS NOT NULL
                       AND NOT m.is_deleted
                       AND NOT c.is_deleted
                       AND c.status = 'active'
                     ORDER BY m.insertion_order ASC",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let mut seen = HashSet::new();
                let mut session_ids = Vec::new();
                for sid in raw_sids {
                    if !sid.trim().is_empty() && seen.insert(sid.clone()) {
                        session_ids.push(sid);
                    }
                }

                sqlx::query(
                    "UPDATE rooms SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE id = $2 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE channels SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE members SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND kind = 'agent' AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                sqlx::query(
                    "UPDATE deliveries SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND status = 'pending' AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(session_ids)
            }
        }
    }

    /// Atomically clear a channel's messages, deliveries, and member context records
    /// (plus optionally retiring specified agent members), and append a `clear` room event.
    pub async fn clear_channel_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        cleared_at: DateTime<Utc>,
        retire_member_ids: &[String],
    ) -> Result<ClearChannelResult, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let status: String = sqlx::query_scalar(
                    "SELECT status FROM channels WHERE room_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;
                if status == "archived" {
                    return Err(DomainError::conflict(
                        "channel_archived",
                        "频道已归档，当前为只读",
                    ));
                }

                let ts = format_ts(cleared_at);
                let mut removed_members: u64 = 0;
                let mut retired_session_ids: BTreeSet<String> = BTreeSet::new();
                let mut notified_channels: BTreeSet<String> = BTreeSet::new();
                notified_channels.insert(channel_id.to_string());
                for member_id in retire_member_ids {
                    let existing_sid: Option<Option<String>> = sqlx::query_scalar(
                        "SELECT session_id FROM members
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND kind = 'agent' AND is_deleted = 0",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    let affected = sqlx::query(
                        "UPDATE members SET is_deleted = 1, deleted_at = ?, updated_at = ?
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND kind = 'agent' AND is_deleted = 0",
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
                    if affected > 0 {
                        removed_members += affected;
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
                        if let Some(Some(sid)) = existing_sid {
                            if !sid.trim().is_empty() {
                                retired_session_ids.insert(sid);
                            }
                        }
                    }
                }
                for sid in &retired_session_ids {
                    let other_channels: Vec<String> = sqlx::query_scalar(
                        "SELECT DISTINCT m.channel_id
                         FROM members m
                         INNER JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                         WHERE m.room_id = ?
                           AND m.channel_id != ?
                           AND m.kind = 'agent'
                           AND LOWER(m.session_id) = LOWER(?)
                           AND m.is_deleted = 0
                           AND c.is_deleted = 0
                           AND c.status = 'active'
                         ORDER BY m.channel_id ASC",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(sid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    for other_ch in other_channels {
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES (?, ?, 'session', ?, NULL, ?)",
                        )
                        .bind(room_id)
                        .bind(&other_ch)
                        .bind(sid)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        notified_channels.insert(other_ch);
                    }
                }

                let removed_messages = sqlx::query(
                    "UPDATE messages SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();

                let removed_deliveries = sqlx::query(
                    "UPDATE deliveries SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();

                sqlx::query(
                    "DELETE FROM member_context_messages WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let removed_context_queries = sqlx::query(
                    "DELETE FROM member_context_queries WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();

                let event_res = sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, 'clear', ?, NULL, ?)",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(room_id)
                .bind(&ts)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let clear_event_id = event_res.last_insert_rowid();

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(notified_channels.iter().map(String::as_str));
                Ok(ClearChannelResult {
                    removed_messages,
                    removed_deliveries,
                    removed_context_queries,
                    removed_members,
                    clear_event_id,
                })
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;

                let status: String = sqlx::query_scalar(
                    "SELECT status FROM channels WHERE room_id = $1 AND id = $2 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("channel_not_found", "频道不存在"))?;
                if status == "archived" {
                    return Err(DomainError::conflict(
                        "channel_archived",
                        "频道已归档，当前为只读",
                    ));
                }

                let mut removed_members: u64 = 0;
                let mut retired_session_ids: BTreeSet<String> = BTreeSet::new();
                let mut notified_channels: BTreeSet<String> = BTreeSet::new();
                notified_channels.insert(channel_id.to_string());
                for member_id in retire_member_ids {
                    let existing_sid: Option<Option<String>> = sqlx::query_scalar(
                        "SELECT session_id FROM members
                         WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND kind = 'agent' AND NOT is_deleted",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    let affected = sqlx::query(
                        "UPDATE members SET is_deleted = true, deleted_at = $1, updated_at = $1
                         WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND kind = 'agent' AND NOT is_deleted",
                    )
                    .bind(cleared_at)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    .rows_affected();
                    if affected > 0 {
                        removed_members += affected;
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'member', $3, NULL, $4)",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(member_id)
                        .bind(cleared_at)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        if let Some(Some(sid)) = existing_sid {
                            if !sid.trim().is_empty() {
                                retired_session_ids.insert(sid);
                            }
                        }
                    }
                }
                for sid in &retired_session_ids {
                    let other_channels: Vec<String> = sqlx::query_scalar(
                        "SELECT DISTINCT m.channel_id
                         FROM members m
                         INNER JOIN channels c ON c.room_id = m.room_id AND c.id = m.channel_id
                         WHERE m.room_id = $1
                           AND m.channel_id != $2
                           AND m.kind = 'agent'
                           AND LOWER(m.session_id) = LOWER($3)
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                         ORDER BY m.channel_id ASC",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(sid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    for other_ch in other_channels {
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'session', $3, NULL, $4)",
                        )
                        .bind(room_id)
                        .bind(&other_ch)
                        .bind(sid)
                        .bind(cleared_at)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        notified_channels.insert(other_ch);
                    }
                }

                let removed_messages = sqlx::query(
                    "UPDATE messages SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND NOT is_deleted",
                )
                .bind(cleared_at)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();

                let removed_deliveries = sqlx::query(
                    "UPDATE deliveries SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND NOT is_deleted",
                )
                .bind(cleared_at)
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();

                sqlx::query(
                    "DELETE FROM member_context_messages WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let removed_context_queries = sqlx::query(
                    "DELETE FROM member_context_queries WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();

                let clear_event_id: i64 = sqlx::query_scalar(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, 'clear', $3, NULL, $4) RETURNING event_id",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(room_id)
                .bind(cleared_at)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(notified_channels.iter().map(String::as_str));
                Ok(ClearChannelResult {
                    removed_messages,
                    removed_deliveries,
                    removed_context_queries,
                    removed_members,
                    clear_event_id,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_domain::models::{Delivery, DeliveryStatus, MemberContextQuery, Message};
    use tempfile::tempdir;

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
        };
        let mut msg2 = Message {
            id: "msg2".into(),
            publication_id: Some("pub2".into()),
            seq: 0,
            sender_id: "m2".into(),
            sender_name: "m2".into(),
            content: "hello c2".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![],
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
            content: "after clear".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![],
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
            .mark_channel_sessions_offline(
                "r_atom",
                "c_act1",
                &["sess-claude".to_string()],
                Utc::now(),
            )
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
}
