use std::collections::HashSet;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use super::helpers::{
    append_room_event_pg_conn, append_room_event_sqlite_conn, hydrate_messages_pg_conn,
    hydrate_messages_sqlite_conn, require_active_channel_pg_conn,
    require_active_channel_sqlite_conn,
};
use super::{BindValue, ClearedQueueDeliveries, PgBind, QueueMessagePage};
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_channels_pg};
use crate::repo::{format_ts, map_sqlx_error, PoolRef, Storage};

impl Storage {
    /// Paginated active delivery queue query aligned with `application/rooms/queries.py::queue`.
    ///
    /// Computes exact `total_messages` across all non-deleted messages with at least one
    /// non-deleted active delivery (`pending`, `submitting`, `queued`), optionally scoped by
    /// `member_id` visibility, and returns descending `seq` pages with `before_seq` cursoring.
    pub async fn select_active_queue_page(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: Option<&str>,
        before_seq: Option<i64>,
        limit: i64,
    ) -> Result<QueueMessagePage, DomainError> {
        let bounded = limit.clamp(1, 200);
        let limit_usize = bounded as usize;
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut base_clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                    "EXISTS (SELECT 1 FROM deliveries d WHERE d.room_id = m.room_id AND d.channel_id = m.channel_id AND d.message_id = m.id AND d.is_deleted = 0 AND d.status IN ('pending', 'submitting', 'queued'))".to_string(),
                ];
                let mut base_binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                if let Some(mid) = member_id {
                    base_clauses.push(
                        "(m.publisher_id = ? OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = ?))"
                            .to_string(),
                    );
                    base_binds.push(BindValue::Text(mid.to_string()));
                    base_binds.push(BindValue::Text(mid.to_string()));
                }

                let count_sql = format!(
                    "SELECT COUNT(*) FROM messages m WHERE {}",
                    base_clauses.join(" AND ")
                );
                let mut cq = sqlx::query_scalar::<_, i64>(&count_sql);
                for b in &base_binds {
                    cq = match b {
                        BindValue::Text(s) => cq.bind(s),
                        BindValue::I64(n) => cq.bind(*n),
                    };
                }
                let total_messages = cq.fetch_one(&mut *conn).await.map_err(map_sqlx_error)?;
                if total_messages == 0 {
                    return Ok(QueueMessagePage {
                        messages: Vec::new(),
                        total_messages: 0,
                        has_more: false,
                        next_before_seq: None,
                    });
                }

                let mut page_clauses = base_clauses;
                let mut page_binds = base_binds;
                if let Some(bseq) = before_seq {
                    page_clauses.push("m.seq < ?".to_string());
                    page_binds.push(BindValue::I64(bseq));
                }
                let page_sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT ?",
                    page_clauses.join(" AND ")
                );
                let mut pq = sqlx::query(&page_sql);
                for b in &page_binds {
                    pq = match b {
                        BindValue::Text(s) => pq.bind(s),
                        BindValue::I64(n) => pq.bind(*n),
                    };
                }
                let rows = pq
                    .bind(bounded + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;
                let has_more = rows.len() > limit_usize;
                let take_len = rows.len().min(limit_usize);
                let row_refs: Vec<&SqliteRow> = rows[..take_len].iter().collect();
                let messages =
                    hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                let next_before_seq = if has_more {
                    messages.last().map(|m| m.seq)
                } else {
                    None
                };
                Ok(QueueMessagePage {
                    messages,
                    total_messages,
                    has_more,
                    next_before_seq,
                })
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut base_clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                    "EXISTS (SELECT 1 FROM deliveries d WHERE d.room_id = m.room_id AND d.channel_id = m.channel_id AND d.message_id = m.id AND NOT d.is_deleted AND d.status IN ('pending', 'submitting', 'queued'))".to_string(),
                ];
                let mut base_binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                if let Some(mid) = member_id {
                    let p1 = next_param();
                    let p2 = next_param();
                    base_clauses.push(format!(
                        "(m.publisher_id = {p1} OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = {p2}))"
                    ));
                    base_binds.push(PgBind::Text(mid.to_string()));
                    base_binds.push(PgBind::Text(mid.to_string()));
                }

                let count_sql = format!(
                    "SELECT COUNT(*)::BIGINT FROM messages m WHERE {}",
                    base_clauses.join(" AND ")
                );
                let mut cq = sqlx::query_scalar::<_, i64>(&count_sql);
                for b in &base_binds {
                    cq = match b {
                        PgBind::Text(s) => cq.bind(s),
                        PgBind::I64(n) => cq.bind(*n),
                        PgBind::Ts(dt) => cq.bind(*dt),
                    };
                }
                let total_messages = cq.fetch_one(&mut *conn).await.map_err(map_sqlx_error)?;
                if total_messages == 0 {
                    return Ok(QueueMessagePage {
                        messages: Vec::new(),
                        total_messages: 0,
                        has_more: false,
                        next_before_seq: None,
                    });
                }

                let mut page_clauses = base_clauses;
                let mut page_binds = base_binds;
                if let Some(bseq) = before_seq {
                    let p = next_param();
                    page_clauses.push(format!("m.seq < {p}"));
                    page_binds.push(PgBind::I64(bseq));
                }
                let limit_p = next_param();
                let page_sql = format!(
                    "SELECT m.id, m.sender_channel_id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.message_kind, m.meta_json, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT {limit_p}",
                    page_clauses.join(" AND ")
                );
                let mut pq = sqlx::query(&page_sql);
                for b in &page_binds {
                    pq = match b {
                        PgBind::Text(s) => pq.bind(s),
                        PgBind::I64(n) => pq.bind(*n),
                        PgBind::Ts(dt) => pq.bind(*dt),
                    };
                }
                let rows = pq
                    .bind(bounded + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;
                let has_more = rows.len() > limit_usize;
                let take_len = rows.len().min(limit_usize);
                let row_refs: Vec<&PgRow> = rows[..take_len].iter().collect();
                let messages =
                    hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                let next_before_seq = if has_more {
                    messages.last().map(|m| m.seq)
                } else {
                    None
                };
                Ok(QueueMessagePage {
                    messages,
                    total_messages,
                    has_more,
                    next_before_seq,
                })
            }
        }
    }

    /// Atomically update `note` and `updated_at` on a matching active `queued` delivery and append
    /// a `'delivery'` room event.
    ///
    /// Mirrors Python `SQLAlchemyDeliveryRepository.delivery_note`.
    pub async fn set_delivery_note_atomic(
        &self,
        session_id: &str,
        client_message_id: &str,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let now_str = format_ts(now);
                let changed = sqlx::query(
                    "UPDATE deliveries
                     SET note = ?, updated_at = ?
                     WHERE target_session_id = ?
                       AND client_message_id = ?
                       AND status = 'queued'
                       AND is_deleted = 0
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(note)
                .bind(&now_str)
                .bind(session_id)
                .bind(client_message_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let mut notified_channels = Vec::with_capacity(changed.len());
                for row in &changed {
                    let rid: String = row.get("room_id");
                    let cid: String = row.get("channel_id");
                    let did: String = row.get("id");
                    let mid: String = row.get("message_id");
                    append_room_event_sqlite_conn(
                        &mut tx,
                        &rid,
                        &cid,
                        "delivery",
                        &did,
                        Some(&mid),
                        now,
                    )
                    .await?;
                    notified_channels.push(cid);
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(notified_channels.iter().map(String::as_str));
                Ok(!changed.is_empty())
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                let target_rows = sqlx::query(
                    "SELECT DISTINCT room_id, channel_id
                     FROM deliveries
                     WHERE target_session_id = $1
                       AND client_message_id = $2
                       AND status = 'queued'
                       AND NOT is_deleted",
                )
                .bind(session_id)
                .bind(client_message_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let targets: Vec<(String, String)> = target_rows
                    .iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id")))
                    .collect();
                if targets.is_empty() {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                }
                lock_channels_pg(&mut tx, &targets).await?;
                let changed = sqlx::query(
                    "UPDATE deliveries
                     SET note = $1, updated_at = $2
                     WHERE target_session_id = $3
                       AND client_message_id = $4
                       AND status = 'queued'
                       AND NOT is_deleted
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(note)
                .bind(now)
                .bind(session_id)
                .bind(client_message_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let mut notified_channels = Vec::with_capacity(changed.len());
                for row in &changed {
                    let rid: String = row.get("room_id");
                    let cid: String = row.get("channel_id");
                    let did: String = row.get("id");
                    let mid: String = row.get("message_id");
                    append_room_event_pg_conn(
                        &mut tx,
                        &rid,
                        &cid,
                        "delivery",
                        &did,
                        Some(&mid),
                        now,
                    )
                    .await?;
                    notified_channels.push(cid);
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(notified_channels.iter().map(String::as_str));
                Ok(!changed.is_empty())
            }
        }
    }

    pub async fn cancel_unfinished_deliveries_for_channel(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<ClearedQueueDeliveries, DomainError> {
        self.cancel_unfinished_deliveries_for_channel_scoped(
            room_id, channel_id, member_id, true, now,
        )
        .await
    }

    pub async fn cancel_unfinished_deliveries_for_channel_scoped(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: Option<&str>,
        collect_codex_targets: bool,
        now: DateTime<Utc>,
    ) -> Result<ClearedQueueDeliveries, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let now_str = format_ts(now);
                let changed_rows = if let Some(mid) = member_id {
                    sqlx::query(
                        "UPDATE deliveries
                         SET is_deleted = 1, deleted_at = ?, updated_at = ?
                         WHERE room_id = ?
                           AND channel_id = ?
                           AND is_deleted = 0
                           AND status IN ('pending', 'submitting', 'queued')
                           AND message_id IN (
                               SELECT m.id FROM messages m
                               WHERE m.room_id = ? AND m.channel_id = ? AND m.is_deleted = 0
                                 AND (
                                     m.publisher_id = ?
                                     OR EXISTS (
                                         SELECT 1 FROM message_recipients mr
                                         WHERE mr.room_id = m.room_id
                                           AND mr.channel_id = m.channel_id
                                           AND mr.message_id = m.id
                                           AND mr.member_id = ?
                                     )
                                 )
                           )
                         RETURNING id, message_id",
                    )
                    .bind(&now_str)
                    .bind(&now_str)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(mid)
                    .bind(mid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "UPDATE deliveries
                         SET is_deleted = 1, deleted_at = ?, updated_at = ?
                         WHERE room_id = ?
                           AND channel_id = ?
                           AND is_deleted = 0
                           AND status IN ('pending', 'submitting', 'queued')
                         RETURNING id, message_id",
                    )
                    .bind(&now_str)
                    .bind(&now_str)
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                };

                let mut distinct_messages = HashSet::new();
                for row in &changed_rows {
                    let delivery_id: String = row.get("id");
                    let msg_id: String = row.get("message_id");
                    distinct_messages.insert(msg_id.clone());
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &delivery_id,
                        Some(&msg_id),
                        now,
                    )
                    .await?;
                }

                let codex_targets: Vec<(String, Option<String>)> = if collect_codex_targets {
                    let target_rows = if let Some(mid) = member_id {
                        sqlx::query(
                            "SELECT target_session_id, queued_submission_id
                             FROM deliveries
                             WHERE room_id = ?
                               AND channel_id = ?
                               AND is_deleted = 1
                               AND status IN ('submitting', 'queued')
                               AND submission_method IS NOT 'steer'
                               AND message_id IN (
                                   SELECT m.id FROM messages m
                                   WHERE m.room_id = ? AND m.channel_id = ? AND m.is_deleted = 0
                                     AND (
                                         m.publisher_id = ?
                                         OR EXISTS (
                                             SELECT 1 FROM message_recipients mr
                                             WHERE mr.room_id = m.room_id
                                               AND mr.channel_id = m.channel_id
                                               AND mr.message_id = m.id
                                               AND mr.member_id = ?
                                         )
                                     )
                               )",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(mid)
                        .bind(mid)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                    } else {
                        sqlx::query(
                            "SELECT target_session_id, queued_submission_id
                             FROM deliveries
                             WHERE room_id = ?
                               AND channel_id = ?
                               AND is_deleted = 1
                               AND status IN ('submitting', 'queued')
                               AND submission_method IS NOT 'steer'",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                    };
                    target_rows
                        .iter()
                        .map(|r| (r.get("target_session_id"), r.get("queued_submission_id")))
                        .collect()
                } else {
                    Vec::new()
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed_rows.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(ClearedQueueDeliveries {
                    removed_messages: distinct_messages.len() as u64,
                    cleared_deliveries: changed_rows.len() as u64,
                    codex_targets,
                })
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let changed_rows = if let Some(mid) = member_id {
                    sqlx::query(
                        "UPDATE deliveries
                         SET is_deleted = true, deleted_at = $1, updated_at = $1
                         WHERE room_id = $2
                           AND channel_id = $3
                           AND NOT is_deleted
                           AND status IN ('pending', 'submitting', 'queued')
                           AND message_id IN (
                               SELECT m.id FROM messages m
                               WHERE m.room_id = $2 AND m.channel_id = $3 AND NOT m.is_deleted
                                 AND (
                                     m.publisher_id = $4
                                     OR EXISTS (
                                         SELECT 1 FROM message_recipients mr
                                         WHERE mr.room_id = m.room_id
                                           AND mr.channel_id = m.channel_id
                                           AND mr.message_id = m.id
                                           AND mr.member_id = $4
                                     )
                                 )
                           )
                         RETURNING id, message_id",
                    )
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(mid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "UPDATE deliveries
                         SET is_deleted = true, deleted_at = $1, updated_at = $1
                         WHERE room_id = $2
                           AND channel_id = $3
                           AND NOT is_deleted
                           AND status IN ('pending', 'submitting', 'queued')
                         RETURNING id, message_id",
                    )
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                };

                let mut distinct_messages = HashSet::new();
                for row in &changed_rows {
                    let delivery_id: String = row.get("id");
                    let msg_id: String = row.get("message_id");
                    distinct_messages.insert(msg_id.clone());
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &delivery_id,
                        Some(&msg_id),
                        now,
                    )
                    .await?;
                }

                let codex_targets: Vec<(String, Option<String>)> = if collect_codex_targets {
                    let target_rows = if let Some(mid) = member_id {
                        sqlx::query(
                            "SELECT target_session_id, queued_submission_id
                             FROM deliveries
                             WHERE room_id = $1
                               AND channel_id = $2
                               AND is_deleted
                               AND status IN ('submitting', 'queued')
                               AND submission_method IS DISTINCT FROM 'steer'
                               AND message_id IN (
                                   SELECT m.id FROM messages m
                                   WHERE m.room_id = $1 AND m.channel_id = $2 AND NOT m.is_deleted
                                     AND (
                                         m.publisher_id = $3
                                         OR EXISTS (
                                             SELECT 1 FROM message_recipients mr
                                             WHERE mr.room_id = m.room_id
                                               AND mr.channel_id = m.channel_id
                                               AND mr.message_id = m.id
                                               AND mr.member_id = $3
                                         )
                                     )
                               )",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(mid)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                    } else {
                        sqlx::query(
                            "SELECT target_session_id, queued_submission_id
                             FROM deliveries
                             WHERE room_id = $1
                               AND channel_id = $2
                               AND is_deleted
                               AND status IN ('submitting', 'queued')
                               AND submission_method IS DISTINCT FROM 'steer'",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                    };
                    target_rows
                        .iter()
                        .map(|r| (r.get("target_session_id"), r.get("queued_submission_id")))
                        .collect()
                } else {
                    Vec::new()
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed_rows.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(ClearedQueueDeliveries {
                    removed_messages: distinct_messages.len() as u64,
                    cleared_deliveries: changed_rows.len() as u64,
                    codex_targets,
                })
            }
        }
    }

    pub async fn cancel_unfinished_deliveries_for_message(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        at: DateTime<Utc>,
    ) -> Result<u64, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM messages WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0 LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if exists.is_none() {
                    return Err(DomainError::not_found("message_not_found", "消息不存在"));
                }
                let changed_ids: Vec<String> = sqlx::query_scalar(
                    "UPDATE deliveries SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND message_id = ? AND is_deleted = 0 AND status IN ('pending', 'submitting', 'queued')
                     RETURNING id",
                )
                .bind(format_ts(at))
                .bind(format_ts(at))
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for delivery_id in &changed_ids {
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed_ids.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(changed_ids.len() as u64)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1::bigint FROM messages WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if exists.is_none() {
                    return Err(DomainError::not_found("message_not_found", "消息不存在"));
                }
                let changed_ids: Vec<String> = sqlx::query_scalar(
                    "UPDATE deliveries SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND message_id = $4 AND NOT is_deleted AND status IN ('pending', 'submitting', 'queued')
                     RETURNING id",
                )
                .bind(at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for delivery_id in &changed_ids {
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed_ids.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(changed_ids.len() as u64)
            }
        }
    }

    // -------------------- Room Events --------------------
}
