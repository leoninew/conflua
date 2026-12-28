use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    Channel, ChannelStatus, Member, MemberGroup, MemberKind, Presence, Room, Session, WorkspaceKind,
};
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use super::locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_channels_pg, lock_room_pg,
    lock_workspace_pg,
};
use super::{format_ts, map_sqlx_error, parse_ts, Storage};
use crate::pool::DbPool;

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
    }
}

fn member_from_pg(row: &PgRow) -> Member {
    let kind_raw: String = row.get("kind");
    let presence_raw: String = row.get("presence");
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
    }
}

impl Storage {
    // -------------------- Rooms --------------------

    pub async fn list_rooms(&self) -> Result<Vec<Room>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at
                     FROM rooms WHERE is_deleted = 0 ORDER BY rowid ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(room_from_sqlite).collect())
            }
            DbPool::Postgres(p) => {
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
        match &self.pool {
            DbPool::Sqlite(p) => {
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
            DbPool::Postgres(p) => {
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
        let filter_status = status.filter(|&s| s != "all");
        match &self.pool {
            DbPool::Sqlite(p) => {
                let rows = if let Some(st) = filter_status {
                    sqlx::query(
                        "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                         FROM channels WHERE room_id = ? AND is_deleted = 0 AND status = ?
                         ORDER BY is_default DESC, created_at ASC",
                    )
                    .bind(room_id)
                    .bind(st)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                         FROM channels WHERE room_id = ? AND is_deleted = 0
                         ORDER BY is_default DESC, created_at ASC",
                    )
                    .bind(room_id)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                };
                Ok(rows.iter().map(channel_from_sqlite).collect())
            }
            DbPool::Postgres(p) => {
                let rows = if let Some(st) = filter_status {
                    sqlx::query(
                        "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                         FROM channels WHERE room_id = $1 AND NOT is_deleted AND status = $2
                         ORDER BY is_default DESC, created_at ASC",
                    )
                    .bind(room_id)
                    .bind(st)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                         FROM channels WHERE room_id = $1 AND NOT is_deleted
                         ORDER BY is_default DESC, created_at ASC",
                    )
                    .bind(room_id)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                };
                Ok(rows.iter().map(channel_from_pg).collect())
            }
        }
    }

    pub async fn find_channel(&self, channel_id: &str) -> Result<Option<Channel>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                     FROM channels WHERE id = ? AND is_deleted = 0",
                )
                .bind(channel_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(channel_from_sqlite))
            }
            DbPool::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, archived_at
                     FROM channels WHERE id = $1 AND NOT is_deleted",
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
                    "INSERT INTO sessions (id, room_id, name, provider, runtime, presence, model, observed_at, created_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT(room_id, id) DO UPDATE SET
                       name = excluded.name,
                       provider = excluded.provider,
                       runtime = excluded.runtime,
                       presence = excluded.presence,
                       model = excluded.model,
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
                    "INSERT INTO sessions (id, room_id, name, provider, runtime, presence, model, observed_at, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                     ON CONFLICT(room_id, id) DO UPDATE SET
                       name = excluded.name,
                       provider = excluded.provider,
                       runtime = excluded.runtime,
                       presence = excluded.presence,
                       model = excluded.model,
                       observed_at = excluded.observed_at,
                       updated_at = $9",
                )
                .bind(&session.id)
                .bind(room_id)
                .bind(&session.name)
                .bind(&session.provider)
                .bind(&session.runtime)
                .bind(session.presence.as_str())
                .bind(&session.model)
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
        match &self.pool {
            DbPool::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, provider, runtime, presence, model, observed_at
                     FROM sessions WHERE room_id = ? ORDER BY rowid ASC",
                )
                .bind(room_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(session_from_sqlite).collect())
            }
            DbPool::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT id, name, provider, runtime, presence, model, observed_at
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

    pub async fn find_session(
        &self,
        room_id: &str,
        session_id: &str,
    ) -> Result<Option<Session>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, name, provider, runtime, presence, model, observed_at
                     FROM sessions WHERE room_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(session_from_sqlite))
            }
            DbPool::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, name, provider, runtime, presence, model, observed_at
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
        match &self.pool {
            DbPool::Sqlite(p) => {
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
            DbPool::Postgres(p) => {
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
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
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
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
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
        match &self.pool {
            DbPool::Sqlite(p) => {
                let sql = if include_deleted {
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at
                     FROM members WHERE room_id = ? AND channel_id = ? ORDER BY rowid ASC"
                } else {
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at
                     FROM members WHERE room_id = ? AND channel_id = ? AND is_deleted = 0 ORDER BY rowid ASC"
                };
                let rows = sqlx::query(sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?;
                Ok(rows.iter().map(member_from_sqlite).collect())
            }
            DbPool::Postgres(p) => {
                let sql = if include_deleted {
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at
                     FROM members WHERE room_id = $1 AND channel_id = $2 ORDER BY insertion_order ASC"
                } else {
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at
                     FROM members WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted ORDER BY insertion_order ASC"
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
        match &self.pool {
            DbPool::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at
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
            DbPool::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at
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
                    "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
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
                    "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, false)",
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
                    "UPDATE members SET session_id = ?, group_id = ?, name = ?, initials = ?, presence = ?, activity = ?, activity_source = ?, observed_at = ?, updated_at = ?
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
                    "UPDATE members SET session_id = $1, group_id = $2, name = $3, initials = $4, presence = $5, activity = $6, activity_source = $7, observed_at = $8, updated_at = $9
                     WHERE room_id = $10 AND channel_id = $11 AND id = $12 AND NOT is_deleted",
                )
                .bind(&member.session_id)
                .bind(&member.group_id)
                .bind(&member.name)
                .bind(&member.initials)
                .bind(member.presence.as_str())
                .bind(&member.activity)
                .bind(&member.activity_source)
                .bind(member.observed_at)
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
}
