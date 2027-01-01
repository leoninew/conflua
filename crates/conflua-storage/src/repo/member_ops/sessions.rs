use std::collections::HashSet;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{HostingMode, Member, Presence, Session, WorkspaceKind};
use sqlx::Row;

use super::helpers::{collect_ordered_room_and_channel_locks, member_from_pg, member_from_sqlite};
use super::{
    ActiveBoundSessionRow, ActiveSessionBinding, GlobalSessionRecord, RoomAgentChannelBinding,
    RoomSessionMember,
};
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channels_pg, lock_room_pg};
use crate::repo::{format_ts, map_sqlx_error, parse_ts, PoolRef, Storage};

impl Storage {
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

    /// Look up all active (non-deleted) members bound to `session_id` (case-insensitive)
    /// across active channels in a non-deleted `room_id`, ordered by channel display order
    /// (default first, then `created_at ASC, id ASC`).
    pub async fn list_room_active_members_by_session_id(
        &self,
        room_id: &str,
        session_id: &str,
    ) -> Result<Vec<RoomSessionMember>, DomainError> {
        let trimmed = session_id.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT c.id AS channel_id,
                            c.name AS channel_name,
                            c.is_default,
                            m.id,
                            m.session_id,
                            m.group_id,
                            m.name,
                            m.kind,
                            m.initials,
                            m.presence,
                            m.activity,
                            m.activity_source,
                            m.observed_at,
                            m.deleted_at,
                            m.hosting_mode,
                            m.last_external_seen_at
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id
                      AND c.id = m.channel_id
                      AND c.is_deleted = 0
                      AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id
                      AND r.is_deleted = 0
                     WHERE m.room_id = ?
                       AND m.is_deleted = 0
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER(?)
                     ORDER BY c.is_default DESC, c.created_at ASC, c.id ASC",
                )
                .bind(room_id)
                .bind(trimmed)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .iter()
                    .map(|r| RoomSessionMember {
                        channel_id: r.get("channel_id"),
                        channel_name: r.get("channel_name"),
                        is_default: r.get::<i64, _>("is_default") != 0,
                        member: member_from_sqlite(r),
                    })
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT c.id AS channel_id,
                            c.name AS channel_name,
                            c.is_default,
                            m.id,
                            m.session_id,
                            m.group_id,
                            m.name,
                            m.kind,
                            m.initials,
                            m.presence,
                            m.activity,
                            m.activity_source,
                            m.observed_at,
                            m.deleted_at,
                            m.hosting_mode,
                            m.last_external_seen_at
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id
                      AND c.id = m.channel_id
                      AND NOT c.is_deleted
                      AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id
                      AND NOT r.is_deleted
                     WHERE m.room_id = $1
                       AND NOT m.is_deleted
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER($2)
                     ORDER BY c.is_default DESC, c.created_at ASC, c.id ASC",
                )
                .bind(room_id)
                .bind(trimmed)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .iter()
                    .map(|r| RoomSessionMember {
                        channel_id: r.get("channel_id"),
                        channel_name: r.get("channel_name"),
                        is_default: r.get("is_default"),
                        member: member_from_pg(r),
                    })
                    .collect())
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
}
