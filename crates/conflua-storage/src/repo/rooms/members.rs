use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Member, MemberGroup, Session};

use super::{
    group_from_pg, group_from_sqlite, member_from_pg, member_from_sqlite, session_from_pg,
    session_from_sqlite,
};
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_pg};
use crate::repo::{format_ts, map_sqlx_error, PoolRef, Storage};

impl Storage {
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
}
