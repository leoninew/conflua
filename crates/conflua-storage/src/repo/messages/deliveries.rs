use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Delivery, HostingMode};
use sqlx::Row;

use super::helpers::{
    append_room_event_pg_conn, append_room_event_sqlite_conn, delivery_from_pg,
    delivery_from_sqlite, parse_capabilities, update_delivery_pg_conn, update_delivery_sqlite_conn,
};
use super::{ClaimedDeliveryRow, INTERRUPTED_SUBMISSION_ERROR};
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_channels_pg};
use crate::repo::{format_ts, map_sqlx_error, PoolRef, Storage};

impl Storage {
    /// Startup recovery: atomically mark all non-deleted `submitting` deliveries as `unknown`
    /// with [`INTERRUPTED_SUBMISSION_ERROR`] and append a `'delivery'` room event for each one.
    ///
    /// Returns `(room_id, channel_id, delivery_id, message_id)` tuples matching Python
    /// `DeliveryRepository.interrupt_submitting`.
    pub async fn interrupt_submitting_deliveries(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<(String, String, String, String)>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let rows = sqlx::query(
                    "SELECT room_id, channel_id, id, message_id
                     FROM deliveries
                     WHERE status = 'submitting' AND delivery_mode = 'push' AND is_deleted = 0
                     ORDER BY rowid ASC",
                )
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if rows.is_empty() {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(Vec::new());
                }
                let changed: Vec<(String, String, String, String)> = rows
                    .iter()
                    .map(|r| {
                        (
                            r.get::<String, _>("room_id"),
                            r.get::<String, _>("channel_id"),
                            r.get::<String, _>("id"),
                            r.get::<String, _>("message_id"),
                        )
                    })
                    .collect();
                sqlx::query(
                    "UPDATE deliveries
                     SET status = 'unknown', updated_at = ?, error = ?
                     WHERE status = 'submitting' AND delivery_mode = 'push' AND is_deleted = 0",
                )
                .bind(format_ts(now))
                .bind(INTERRUPTED_SUBMISSION_ERROR)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for (room_id, channel_id, delivery_id, message_id) in &changed {
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(changed.iter().map(|(_, cid, _, _)| cid.as_str()));
                Ok(changed)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                let target_rows = sqlx::query(
                    "SELECT DISTINCT room_id, channel_id
                     FROM deliveries
                     WHERE status = 'submitting' AND delivery_mode = 'push' AND NOT is_deleted
                     ORDER BY room_id ASC, channel_id ASC",
                )
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if target_rows.is_empty() {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(Vec::new());
                }
                let targets: Vec<(String, String)> = target_rows
                    .iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id")))
                    .collect();
                lock_channels_pg(&mut tx, &targets).await?;
                let rows = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'unknown', updated_at = $1, error = $2
                     WHERE status = 'submitting' AND delivery_mode = 'push' AND NOT is_deleted
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(now)
                .bind(INTERRUPTED_SUBMISSION_ERROR)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let changed: Vec<(String, String, String, String)> = rows
                    .iter()
                    .map(|r| {
                        (
                            r.get::<String, _>("room_id"),
                            r.get::<String, _>("channel_id"),
                            r.get::<String, _>("id"),
                            r.get::<String, _>("message_id"),
                        )
                    })
                    .collect();
                for (room_id, channel_id, delivery_id, message_id) in &changed {
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(changed.iter().map(|(_, cid, _, _)| cid.as_str()));
                Ok(changed)
            }
        }
    }

    /// Lightweight read-only probe returning distinct active `(room_id, channel_id)` pairs that
    /// currently have at least one eligible `pending` delivery (no write locks, no full room scan).
    pub async fn list_pending_delivery_channels(
        &self,
        excluded_sessions: &HashSet<String>,
    ) -> Result<Vec<(String, String)>, DomainError> {
        let now = Utc::now();
        let mut excluded: Vec<&str> = excluded_sessions.iter().map(String::as_str).collect();
        excluded.sort_unstable();

        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let now_str = format_ts(now);
                let excl_clause = if excluded.is_empty() {
                    String::new()
                } else {
                    let placeholders = vec!["?"; excluded.len()].join(", ");
                    format!(" AND d.target_session_id NOT IN ({placeholders})")
                };
                let sql = format!(
                    "SELECT DISTINCT d.room_id, d.channel_id
                     FROM deliveries d
                     JOIN messages m
                       ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                     JOIN channels c
                       ON c.room_id = d.room_id AND c.id = d.channel_id
                     JOIN rooms r
                       ON r.id = d.room_id
                     JOIN members mb
                       ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                     WHERE d.status = 'pending'
                       AND d.delivery_mode = 'push'
                       AND mb.hosting_mode = 'managed'
                       AND d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND c.is_deleted = 0
                       AND c.status = 'active'
                       AND r.is_deleted = 0
                       AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= ?)
                       AND NOT EXISTS (
                           SELECT 1 FROM deliveries active
                           WHERE active.target_session_id = d.target_session_id
                             AND active.status = 'submitting'
                             AND active.is_deleted = 0
                       ){excl_clause}
                     ORDER BY d.room_id ASC, d.channel_id ASC"
                );
                let mut q = sqlx::query(&sql).bind(&now_str);
                for sid in &excluded {
                    q = q.bind(*sid);
                }
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id")))
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = if excluded.is_empty() {
                    sqlx::query(
                        "SELECT DISTINCT d.room_id, d.channel_id
                         FROM deliveries d
                         JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         JOIN rooms r
                           ON r.id = d.room_id
                         JOIN members mb
                           ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                         WHERE d.status = 'pending'
                           AND d.delivery_mode = 'push'
                           AND mb.hosting_mode = 'managed'
                           AND NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $1)
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries active
                               WHERE active.target_session_id = d.target_session_id
                                 AND active.status = 'submitting'
                                 AND NOT active.is_deleted
                           )
                         ORDER BY d.room_id ASC, d.channel_id ASC",
                    )
                    .bind(now)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "SELECT DISTINCT d.room_id, d.channel_id
                         FROM deliveries d
                         JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         JOIN rooms r
                           ON r.id = d.room_id
                         JOIN members mb
                           ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                         WHERE d.status = 'pending'
                           AND d.delivery_mode = 'push'
                           AND mb.hosting_mode = 'managed'
                           AND NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $1)
                           AND NOT (d.target_session_id = ANY($2::text[]))
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries active
                               WHERE active.target_session_id = d.target_session_id
                                 AND active.status = 'submitting'
                                 AND NOT active.is_deleted
                           )
                         ORDER BY d.room_id ASC, d.channel_id ASC",
                    )
                    .bind(now)
                    .bind(&excluded)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                };
                Ok(rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id")))
                    .collect())
            }
        }
    }

    /// Lock `(room_id, channel_id)` and atomically transition the earliest eligible `pending`
    /// delivery to `submitting` (`WHERE status = 'pending' AND is_deleted = false`), returning
    /// the full claim payload needed for dispatch.
    pub async fn claim_next_pending_delivery_in_channel(
        &self,
        room_id: &str,
        channel_id: &str,
        excluded_sessions: &HashSet<String>,
        now: DateTime<Utc>,
    ) -> Result<Option<ClaimedDeliveryRow>, DomainError> {
        let mut excluded: Vec<&str> = excluded_sessions.iter().map(String::as_str).collect();
        excluded.sort_unstable();

        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let now_str = format_ts(now);
                let excl_clause = if excluded.is_empty() {
                    String::new()
                } else {
                    let placeholders = vec!["?"; excluded.len()].join(", ");
                    format!(" AND d.target_session_id NOT IN ({placeholders})")
                };
                let select_sql = format!(
                    "SELECT d.id AS delivery_id, d.message_id, d.target_member_id, d.target_session_id
                     FROM deliveries d
                     JOIN messages m
                       ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                     JOIN channels c
                       ON c.room_id = d.room_id AND c.id = d.channel_id
                     JOIN rooms r
                       ON r.id = d.room_id
                     JOIN members mb
                       ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                     WHERE d.room_id = ?
                       AND d.channel_id = ?
                       AND d.status = 'pending'
                       AND d.delivery_mode = 'push'
                       AND mb.hosting_mode = 'managed'
                       AND d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND c.is_deleted = 0
                       AND c.status = 'active'
                       AND r.is_deleted = 0
                       AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= ?)
                       AND NOT EXISTS (
                           SELECT 1 FROM deliveries active
                           WHERE active.target_session_id = d.target_session_id
                             AND active.status = 'submitting'
                             AND active.is_deleted = 0
                       ){excl_clause}
                     ORDER BY d.rowid ASC
                     LIMIT 1"
                );
                let mut q = sqlx::query(&select_sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&now_str);
                for sid in &excluded {
                    q = q.bind(*sid);
                }
                let Some(cand) = q.fetch_optional(&mut *tx).await.map_err(map_sqlx_error)? else {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(None);
                };

                let delivery_id: String = cand.get("delivery_id");
                let message_id: String = cand.get("message_id");
                let target_member_id: String = cand.get("target_member_id");
                let target_session_id: String = cand.get("target_session_id");

                let updated = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'submitting',
                         updated_at = ?,
                         attempt_count = attempt_count + 1,
                         next_attempt_at = NULL
                     WHERE room_id = ? AND channel_id = ? AND id = ?
                       AND status = 'pending' AND delivery_mode = 'push' AND is_deleted = 0",
                )
                .bind(&now_str)
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if updated != 1 {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(None);
                }

                let delivery_row = sqlx::query(
                    "SELECT id, target_member_id, target_session_id, client_message_id, status, delivery_mode, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, deleted_at
                     FROM deliveries
                     WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let delivery = delivery_from_sqlite(&delivery_row);

                let msg_row = sqlx::query(
                    "SELECT seq, sender_channel_id, publisher_id, content, capabilities, reply_to_message_id
                     FROM messages
                     WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&message_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let message_seq: i64 = msg_row.get("seq");
                let raw_sender_channel_id: String = msg_row.get("sender_channel_id");
                let sender_id: String = msg_row.get("publisher_id");
                let message_content: String = msg_row.get("content");
                let caps_raw: String = msg_row.get("capabilities");
                let reply_to_message_id: Option<String> = msg_row.get("reply_to_message_id");

                let reply_to_message_seq = if let Some(ref reply_id) = reply_to_message_id {
                    sqlx::query_scalar(
                        "SELECT seq FROM messages
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(reply_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    None
                };

                let sender_name: String = sqlx::query_scalar(
                    "SELECT name FROM members WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(&raw_sender_channel_id)
                .bind(&sender_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .unwrap_or_default();
                let sender_channel_id =
                    (raw_sender_channel_id != channel_id).then_some(raw_sender_channel_id);

                let recipient_row = sqlx::query(
                    "SELECT name, hosting_mode FROM members WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&target_member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let recipient_name: String = recipient_row
                    .as_ref()
                    .map(|r| r.get("name"))
                    .unwrap_or_default();
                let target_member_hosting_mode = recipient_row
                    .as_ref()
                    .and_then(|r| HostingMode::parse(&r.get::<String, _>("hosting_mode")))
                    .unwrap_or(HostingMode::Managed);

                let ws_row = sqlx::query(
                    "SELECT c.worktree_path, r.workspace_path
                     FROM channels c
                     JOIN rooms r ON r.id = c.room_id
                     WHERE c.room_id = ? AND c.id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let worktree_path: Option<String> = ws_row.get("worktree_path");
                let room_workspace: String = ws_row.get("workspace_path");
                let workspace_path = worktree_path
                    .filter(|p| !p.is_empty())
                    .unwrap_or(room_workspace);

                let session_runtime: Option<String> =
                    sqlx::query_scalar("SELECT runtime FROM sessions WHERE room_id = ? AND id = ?")
                        .bind(room_id)
                        .bind(&target_session_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(Some(ClaimedDeliveryRow {
                    room_id: room_id.to_string(),
                    channel_id: channel_id.to_string(),
                    message_id,
                    message_seq,
                    message_content,
                    capabilities: parse_capabilities(&caps_raw),
                    reply_to_message_seq,
                    sender_id,
                    sender_name,
                    sender_channel_id,
                    recipient_id: target_member_id,
                    recipient_name,
                    target_member_hosting_mode,
                    workspace_path,
                    session_runtime,
                    delivery,
                }))
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;

                let cand = if excluded.is_empty() {
                    sqlx::query(
                        "SELECT d.id AS delivery_id, d.message_id, d.target_member_id, d.target_session_id
                         FROM deliveries d
                         JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         JOIN rooms r
                           ON r.id = d.room_id
                         JOIN members mb
                           ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                         WHERE d.room_id = $1
                           AND d.channel_id = $2
                           AND d.status = 'pending'
                           AND d.delivery_mode = 'push'
                           AND mb.hosting_mode = 'managed'
                           AND NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $3)
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries active
                               WHERE active.target_session_id = d.target_session_id
                                 AND active.status = 'submitting'
                                 AND NOT active.is_deleted
                           )
                         ORDER BY d.insertion_order ASC
                         LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(now)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "SELECT d.id AS delivery_id, d.message_id, d.target_member_id, d.target_session_id
                         FROM deliveries d
                         JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         JOIN rooms r
                           ON r.id = d.room_id
                         JOIN members mb
                           ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                         WHERE d.room_id = $1
                           AND d.channel_id = $2
                           AND d.status = 'pending'
                           AND d.delivery_mode = 'push'
                           AND mb.hosting_mode = 'managed'
                           AND NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $3)
                           AND NOT (d.target_session_id = ANY($4::text[]))
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries active
                               WHERE active.target_session_id = d.target_session_id
                                 AND active.status = 'submitting'
                                 AND NOT active.is_deleted
                           )
                         ORDER BY d.insertion_order ASC
                         LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(now)
                    .bind(&excluded)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                };

                let Some(cand) = cand else {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(None);
                };

                let delivery_id: String = cand.get("delivery_id");
                let message_id: String = cand.get("message_id");
                let target_member_id: String = cand.get("target_member_id");
                let target_session_id: String = cand.get("target_session_id");

                let updated = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'submitting',
                         updated_at = $1,
                         attempt_count = attempt_count + 1,
                         next_attempt_at = NULL
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4
                       AND status = 'pending' AND delivery_mode = 'push' AND NOT is_deleted",
                )
                .bind(now)
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if updated != 1 {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(None);
                }

                let delivery_row = sqlx::query(
                    "SELECT id, target_member_id, target_session_id, client_message_id, status, delivery_mode, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, deleted_at
                     FROM deliveries
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let delivery = delivery_from_pg(&delivery_row);

                let msg_row = sqlx::query(
                    "SELECT seq, sender_channel_id, publisher_id, content, capabilities, reply_to_message_id
                     FROM messages
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&message_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let message_seq: i64 = msg_row.get("seq");
                let raw_sender_channel_id: String = msg_row.get("sender_channel_id");
                let sender_id: String = msg_row.get("publisher_id");
                let message_content: String = msg_row.get("content");
                let caps_raw: String = msg_row.get("capabilities");
                let reply_to_message_id: Option<String> = msg_row.get("reply_to_message_id");

                let reply_to_message_seq = if let Some(ref reply_id) = reply_to_message_id {
                    sqlx::query_scalar(
                        "SELECT seq FROM messages
                         WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(reply_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    None
                };

                let sender_name: String = sqlx::query_scalar(
                    "SELECT name FROM members WHERE room_id = $1 AND channel_id = $2 AND id = $3",
                )
                .bind(room_id)
                .bind(&raw_sender_channel_id)
                .bind(&sender_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .unwrap_or_default();
                let sender_channel_id =
                    (raw_sender_channel_id != channel_id).then_some(raw_sender_channel_id);

                let recipient_row = sqlx::query(
                    "SELECT name, hosting_mode FROM members WHERE room_id = $1 AND channel_id = $2 AND id = $3",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&target_member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let recipient_name: String = recipient_row
                    .as_ref()
                    .map(|r| r.get("name"))
                    .unwrap_or_default();
                let target_member_hosting_mode = recipient_row
                    .as_ref()
                    .and_then(|r| HostingMode::parse(&r.get::<String, _>("hosting_mode")))
                    .unwrap_or(HostingMode::Managed);

                let ws_row = sqlx::query(
                    "SELECT c.worktree_path, r.workspace_path
                     FROM channels c
                     JOIN rooms r ON r.id = c.room_id
                     WHERE c.room_id = $1 AND c.id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let worktree_path: Option<String> = ws_row.get("worktree_path");
                let room_workspace: String = ws_row.get("workspace_path");
                let workspace_path = worktree_path
                    .filter(|p| !p.is_empty())
                    .unwrap_or(room_workspace);

                let session_runtime: Option<String> = sqlx::query_scalar(
                    "SELECT runtime FROM sessions WHERE room_id = $1 AND id = $2",
                )
                .bind(room_id)
                .bind(&target_session_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(Some(ClaimedDeliveryRow {
                    room_id: room_id.to_string(),
                    channel_id: channel_id.to_string(),
                    message_id,
                    message_seq,
                    message_content,
                    capabilities: parse_capabilities(&caps_raw),
                    reply_to_message_seq,
                    sender_id,
                    sender_name,
                    sender_channel_id,
                    recipient_id: target_member_id,
                    recipient_name,
                    target_member_hosting_mode,
                    workspace_path,
                    session_runtime,
                    delivery,
                }))
            }
        }
    }

    /// Lock `(room_id, channel_id)`, update the delivery status/receipt, and append the matching
    /// `room_events` row atomically inside a single transaction.
    pub async fn complete_delivery_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        delivery: &Delivery,
    ) -> Result<(), DomainError> {
        delivery.validate_submission()?;
        let event_at = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                update_delivery_sqlite_conn(&mut tx, room_id, channel_id, delivery).await?;
                append_room_event_sqlite_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "delivery",
                    &delivery.id,
                    Some(message_id),
                    event_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                update_delivery_pg_conn(&mut tx, room_id, channel_id, delivery).await?;
                append_room_event_pg_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "delivery",
                    &delivery.id,
                    Some(message_id),
                    event_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
            }
        }
        Ok(())
    }

    /// Atomically defer a `submitting` delivery back to `pending` with a retry note and
    /// `next_attempt_at` timestamp, appending a `'delivery'` room event when transitioned.
    #[allow(clippy::too_many_arguments)]
    pub async fn defer_delivery_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        delivery_id: &str,
        reason: &str,
        next_attempt_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let next_str = format_ts(next_attempt_at);
                let now_str = format_ts(now);
                let affected = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'pending',
                         note = ?,
                         next_attempt_at = ?,
                         updated_at = ?
                     WHERE room_id = ?
                       AND channel_id = ?
                       AND message_id = ?
                       AND id = ?
                       AND is_deleted = 0
                       AND status = 'submitting'",
                )
                .bind(reason)
                .bind(&next_str)
                .bind(&now_str)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .bind(delivery_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if affected > 0 {
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if affected > 0 {
                    self.notify_channel_event(channel_id);
                }
                Ok(affected > 0)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let affected = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'pending',
                         note = $1,
                         next_attempt_at = $2,
                         updated_at = $3
                     WHERE room_id = $4
                       AND channel_id = $5
                       AND message_id = $6
                       AND id = $7
                       AND NOT is_deleted
                       AND status = 'submitting'",
                )
                .bind(reason)
                .bind(next_attempt_at)
                .bind(now)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .bind(delivery_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if affected > 0 {
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if affected > 0 {
                    self.notify_channel_event(channel_id);
                }
                Ok(affected > 0)
            }
        }
    }

    pub async fn update_delivery(
        &self,
        room_id: &str,
        channel_id: &str,
        delivery: &Delivery,
    ) -> Result<(), DomainError> {
        delivery.validate_submission()?;
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                update_delivery_sqlite_conn(&mut tx, room_id, channel_id, delivery).await?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                update_delivery_pg_conn(&mut tx, room_id, channel_id, delivery).await?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    pub async fn count_active_deliveries(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM deliveries
                 WHERE room_id = ? AND channel_id = ? AND is_deleted = 0 AND status IN ('pending', 'submitting', 'queued')",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM deliveries
                 WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted AND status IN ('pending', 'submitting', 'queued')",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
        }
    }

    pub async fn delivery_status_counts(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<HashMap<String, i64>, DomainError> {
        let mut counts = HashMap::new();
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT status, COUNT(*) AS cnt FROM deliveries
                     WHERE room_id = ? AND channel_id = ? AND is_deleted = 0
                     GROUP BY status",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                for row in rows {
                    let status: String = row.get("status");
                    let cnt: i64 = row.get("cnt");
                    counts.insert(status, cnt);
                }
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT status, COUNT(*) AS cnt FROM deliveries
                     WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted
                     GROUP BY status",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                for row in rows {
                    let status: String = row.get("status");
                    let cnt: i64 = row.get("cnt");
                    counts.insert(status, cnt);
                }
            }
        }
        Ok(counts)
    }
}
