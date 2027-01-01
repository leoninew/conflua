use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use sqlx::Row;

use super::offline_session_activity;
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_pg};
use crate::repo::{format_ts, map_sqlx_error, Storage};

impl Storage {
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
}
