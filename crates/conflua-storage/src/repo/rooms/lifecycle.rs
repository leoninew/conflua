use std::collections::{BTreeSet, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use sqlx::Row;

use super::ClearChannelResult;
use crate::pool::DbPool;
use crate::repo::locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_channels_pg, lock_room_pg,
};
use crate::repo::{format_ts, map_sqlx_error, Storage};

impl Storage {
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
