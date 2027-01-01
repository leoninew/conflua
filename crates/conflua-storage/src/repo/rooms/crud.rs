use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Channel, Member, Room, WorkspaceKind};

use super::{room_from_pg, room_from_sqlite, workspace_path_identity};
use crate::pool::DbPool;
use crate::repo::locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_channels_pg, lock_room_pg,
    lock_workspace_pg,
};
use crate::repo::{format_ts, map_sqlx_error, PoolRef, Storage};

impl Storage {
    pub async fn list_rooms(&self) -> Result<Vec<Room>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, room_kind, created_at, deleted_at
                     FROM rooms WHERE is_deleted = 0 ORDER BY rowid ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(room_from_sqlite).collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, room_kind, created_at, deleted_at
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
                    "SELECT id, name, workspace_path, raw_workspace_path, description, room_kind, created_at, deleted_at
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
                    "SELECT id, name, workspace_path, raw_workspace_path, description, room_kind, created_at, deleted_at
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
                    "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&room.id)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.name)
                .bind(&room.description)
                .bind(room.room_kind.as_str())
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
                    "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, false)",
                )
                .bind(&room.id)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.name)
                .bind(&room.description)
                .bind(room.room_kind.as_str())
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
                    "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&room.id)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.name)
                .bind(&room.description)
                .bind(room.room_kind.as_str())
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
                    "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, false)",
                )
                .bind(&room.id)
                .bind(&room.workspace_path)
                .bind(&room.raw_workspace_path)
                .bind(&room.name)
                .bind(&room.description)
                .bind(room.room_kind.as_str())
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
}
