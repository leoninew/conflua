use std::collections::HashSet;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{DeliveryMode, DeliveryStatus, MemberContextQuery, RoomEvent};
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use super::filter::sqlite_placeholders;
use super::helpers::{
    append_room_event_pg_conn, append_room_event_sqlite_conn, hydrate_messages_pg_conn,
    hydrate_messages_sqlite_conn, require_active_channel_pg_conn,
    require_active_channel_sqlite_conn,
};
use super::{AckMemberInboxResult, InboxItem, MemberInboxPage};
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg};
use crate::repo::{format_ts, map_sqlx_error, parse_ts, PoolRef, Storage};

impl Storage {
    pub async fn append_room_event(
        &self,
        room_id: &str,
        channel_id: &str,
        kind: &str,
        entity_id: &str,
        message_id: Option<&str>,
    ) -> Result<i64, DomainError> {
        let now = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let id = append_room_event_sqlite_conn(
                    &mut tx, room_id, channel_id, kind, entity_id, message_id, now,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(id)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let id = append_room_event_pg_conn(
                    &mut tx, room_id, channel_id, kind, entity_id, message_id, now,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(id)
            }
        }
    }

    pub async fn list_room_events_after(
        &self,
        room_id: &str,
        channel_id: &str,
        after_event_id: i64,
        limit: i64,
    ) -> Result<Vec<RoomEvent>, DomainError> {
        let bounded = limit.clamp(1, 201);
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT event_id, room_id, channel_id, kind, entity_id, message_id, created_at
                     FROM room_events WHERE room_id = ? AND channel_id = ? AND event_id > ?
                     ORDER BY event_id ASC LIMIT ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(after_event_id)
                .bind(bounded)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .iter()
                    .map(|r| RoomEvent {
                        event_id: r.get("event_id"),
                        room_id: r.get("room_id"),
                        channel_id: r.get("channel_id"),
                        kind: r.get("kind"),
                        entity_id: r.get("entity_id"),
                        message_id: r.get("message_id"),
                        created_at: parse_ts(&r.get::<String, _>("created_at")),
                    })
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT event_id, room_id, channel_id, kind, entity_id, message_id, created_at
                     FROM room_events WHERE room_id = $1 AND channel_id = $2 AND event_id > $3
                     ORDER BY event_id ASC LIMIT $4",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(after_event_id)
                .bind(bounded)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .iter()
                    .map(|r| RoomEvent {
                        event_id: r.get("event_id"),
                        room_id: r.get("room_id"),
                        channel_id: r.get("channel_id"),
                        kind: r.get("kind"),
                        entity_id: r.get("entity_id"),
                        message_id: r.get("message_id"),
                        created_at: r.get("created_at"),
                    })
                    .collect())
            }
        }
    }

    pub async fn latest_event_id(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        let max_id: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT MAX(event_id) FROM room_events WHERE room_id = ? AND channel_id = ?",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT MAX(event_id) FROM room_events WHERE room_id = $1 AND channel_id = $2",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(max_id.unwrap_or(0))
    }

    pub async fn has_clear_event_after(
        &self,
        room_id: &str,
        channel_id: &str,
        after_event_id: i64,
    ) -> Result<bool, DomainError> {
        let exists: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT 1 FROM room_events
                 WHERE room_id = ? AND channel_id = ? AND kind = 'clear' AND event_id > ?
                 LIMIT 1",
            )
            .bind(room_id)
            .bind(channel_id)
            .bind(after_event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT 1::BIGINT FROM room_events
                 WHERE room_id = $1 AND channel_id = $2 AND kind = 'clear' AND event_id > $3
                 LIMIT 1",
            )
            .bind(room_id)
            .bind(channel_id)
            .bind(after_event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(exists.is_some())
    }

    pub async fn room_event_exists(
        &self,
        room_id: &str,
        event_id: i64,
    ) -> Result<bool, DomainError> {
        let exists: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT 1 FROM room_events WHERE room_id = ? AND event_id = ? LIMIT 1",
            )
            .bind(room_id)
            .bind(event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT 1::BIGINT FROM room_events WHERE room_id = $1 AND event_id = $2 LIMIT 1",
            )
            .bind(room_id)
            .bind(event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(exists.is_some())
    }

    // -------------------- Member Inbox (External / Pull Delivery) --------------------

    /// List pull-mode inbox deliveries for a specific channel member ordered chronologically
    /// (`m.seq ASC`), anchored to a channel `event_id` read prior to scanning rows so callers
    /// implementing two-phase `pull -> ws(after_event_id)` never miss concurrent arrivals.
    pub async fn list_member_inbox(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        limit: i64,
        include_acked: bool,
    ) -> Result<MemberInboxPage, DomainError> {
        let bounded = limit.clamp(1, 200);
        let fetch_limit = bounded + 1;
        let status_clause = if include_acked {
            "d.status IN ('queued', 'received')"
        } else {
            "d.status = 'queued'"
        };

        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let event_id: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(event_id), 0)
                     FROM room_events
                     WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;

                let sql = format!(
                    "SELECT d.id AS delivery_id,
                            d.status AS delivery_status,
                            d.delivery_mode AS delivery_mode,
                            d.created_at AS delivery_created_at,
                            d.received_at AS delivery_received_at,
                            m.id,
                            m.sender_channel_id,
                            m.publisher_id,
                            m.reply_to_message_id,
                            m.seq,
                            m.publication_id,
                            m.content,
                            m.capabilities,
                            m.message_kind,
                            m.meta_json,
                            m.created_at
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id
                      AND m.channel_id = d.channel_id
                      AND m.id = d.message_id
                     WHERE d.room_id = ?
                       AND d.channel_id = ?
                       AND d.target_member_id = ?
                       AND d.delivery_mode = 'pull'
                       AND d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND {status_clause}
                     ORDER BY m.seq ASC, d.rowid ASC
                     LIMIT ?"
                );
                let mut rows = sqlx::query(&sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .bind(fetch_limit)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;
                let has_more = rows.len() > bounded as usize;
                if has_more {
                    rows.truncate(bounded as usize);
                }
                let row_refs: Vec<&SqliteRow> = rows.iter().collect();
                let messages =
                    hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                let mut items = Vec::with_capacity(rows.len());
                for (row, message) in rows.iter().zip(messages) {
                    let delivery_id: String = row.get("delivery_id");
                    let status_raw: String = row.get("delivery_status");
                    let mode_raw: String = row.get("delivery_mode");
                    let created_raw: String = row.get("delivery_created_at");
                    let received_at = row
                        .get::<Option<String>, _>("delivery_received_at")
                        .map(|s| parse_ts(&s));
                    items.push(InboxItem {
                        delivery_id,
                        status: DeliveryStatus::parse(&status_raw)
                            .unwrap_or(DeliveryStatus::Queued),
                        delivery_mode: DeliveryMode::parse(&mode_raw).unwrap_or(DeliveryMode::Pull),
                        created_at: parse_ts(&created_raw),
                        received_at,
                        message,
                    });
                }
                Ok(MemberInboxPage {
                    event_id,
                    items,
                    has_more,
                })
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let event_id: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(event_id), 0)
                     FROM room_events
                     WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;

                let sql = format!(
                    "SELECT d.id AS delivery_id,
                            d.status AS delivery_status,
                            d.delivery_mode AS delivery_mode,
                            d.created_at AS delivery_created_at,
                            d.received_at AS delivery_received_at,
                            m.id,
                            m.sender_channel_id,
                            m.publisher_id,
                            m.reply_to_message_id,
                            m.seq,
                            m.publication_id,
                            m.content,
                            m.capabilities,
                            m.message_kind,
                            m.meta_json,
                            m.created_at
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id
                      AND m.channel_id = d.channel_id
                      AND m.id = d.message_id
                     WHERE d.room_id = $1
                       AND d.channel_id = $2
                       AND d.target_member_id = $3
                       AND d.delivery_mode = 'pull'
                       AND NOT d.is_deleted
                       AND NOT m.is_deleted
                       AND {status_clause}
                     ORDER BY m.seq ASC, d.insertion_order ASC
                     LIMIT $4"
                );
                let mut rows = sqlx::query(&sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .bind(fetch_limit)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;
                let has_more = rows.len() > bounded as usize;
                if has_more {
                    rows.truncate(bounded as usize);
                }
                let row_refs: Vec<&PgRow> = rows.iter().collect();
                let messages =
                    hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                let mut items = Vec::with_capacity(rows.len());
                for (row, message) in rows.iter().zip(messages) {
                    let delivery_id: String = row.get("delivery_id");
                    let status_raw: String = row.get("delivery_status");
                    let mode_raw: String = row.get("delivery_mode");
                    let created_at: DateTime<Utc> = row.get("delivery_created_at");
                    let received_at: Option<DateTime<Utc>> = row.get("delivery_received_at");
                    items.push(InboxItem {
                        delivery_id,
                        status: DeliveryStatus::parse(&status_raw)
                            .unwrap_or(DeliveryStatus::Queued),
                        delivery_mode: DeliveryMode::parse(&mode_raw).unwrap_or(DeliveryMode::Pull),
                        created_at,
                        received_at,
                        message,
                    });
                }
                Ok(MemberInboxPage {
                    event_id,
                    items,
                    has_more,
                })
            }
        }
    }

    /// Atomically and idempotently acknowledge pull-mode (`delivery_mode = 'pull' AND status = 'queued'`)
    /// inbox deliveries for `member_id` matching `delivery_ids` and/or `up_to_seq`, transitioning
    /// them to `received` and appending `'delivery'` room events.
    pub async fn ack_member_inbox_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        delivery_ids: &[String],
        up_to_seq: Option<i64>,
        now: DateTime<Utc>,
    ) -> Result<AckMemberInboxResult, DomainError> {
        let mut cleaned_ids = Vec::new();
        let mut seen = HashSet::new();
        for raw in delivery_ids {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                cleaned_ids.push(trimmed.to_string());
            }
        }
        if cleaned_ids.is_empty() && up_to_seq.is_none() {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        if up_to_seq.is_some_and(|seq| seq < 1) {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }

        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;

                let mut selector_parts = Vec::new();
                if !cleaned_ids.is_empty() {
                    selector_parts.push(format!(
                        "d.id IN ({})",
                        sqlite_placeholders(cleaned_ids.len())
                    ));
                }
                if up_to_seq.is_some() {
                    selector_parts.push("m.seq <= ?".to_string());
                }
                let selector = selector_parts.join(" OR ");
                let select_sql = format!(
                    "SELECT d.id, d.message_id
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id
                      AND m.channel_id = d.channel_id
                      AND m.id = d.message_id
                     WHERE d.room_id = ?
                       AND d.channel_id = ?
                       AND d.target_member_id = ?
                       AND d.delivery_mode = 'pull'
                       AND d.status = 'queued'
                       AND d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND ({selector})
                     ORDER BY m.seq ASC, d.rowid ASC"
                );
                let mut q = sqlx::query(&select_sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id);
                for did in &cleaned_ids {
                    q = q.bind(did);
                }
                if let Some(seq) = up_to_seq {
                    q = q.bind(seq);
                }
                let rows = q.fetch_all(&mut *tx).await.map_err(map_sqlx_error)?;

                let now_str = format_ts(now);
                let mut acked_ids = Vec::with_capacity(rows.len());
                let mut last_event_id: Option<i64> = None;
                for row in &rows {
                    let did: String = row.get("id");
                    let mid: String = row.get("message_id");
                    let updated = sqlx::query(
                        "UPDATE deliveries
                         SET status = 'received',
                             received_at = ?,
                             updated_at = ?
                         WHERE room_id = ?
                           AND channel_id = ?
                           AND id = ?
                           AND delivery_mode = 'pull'
                           AND status = 'queued'
                           AND is_deleted = 0",
                    )
                    .bind(&now_str)
                    .bind(&now_str)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&did)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    .rows_affected();
                    if updated == 1 {
                        let ev_id = append_room_event_sqlite_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            "delivery",
                            &did,
                            Some(&mid),
                            now,
                        )
                        .await?;
                        last_event_id = Some(ev_id);
                        acked_ids.push(did);
                    }
                }

                let event_id = match last_event_id {
                    Some(ev_id) => ev_id,
                    None => sqlx::query_scalar(
                        "SELECT COALESCE(MAX(event_id), 0)
                         FROM room_events
                         WHERE room_id = ? AND channel_id = ?",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?,
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                if !acked_ids.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(AckMemberInboxResult {
                    acked_count: acked_ids.len(),
                    delivery_ids: acked_ids,
                    event_id,
                })
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;

                let mut next_idx = 4usize;
                let mut next_param = || {
                    let p = format!("${next_idx}");
                    next_idx += 1;
                    p
                };
                let mut selector_parts = Vec::new();
                if !cleaned_ids.is_empty() {
                    let ids_param = next_param();
                    selector_parts.push(format!("d.id = ANY({ids_param}::text[])"));
                }
                if up_to_seq.is_some() {
                    let seq_param = next_param();
                    selector_parts.push(format!("m.seq <= {seq_param}"));
                }
                let selector = selector_parts.join(" OR ");
                let select_sql = format!(
                    "SELECT d.id, d.message_id
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id
                      AND m.channel_id = d.channel_id
                      AND m.id = d.message_id
                     WHERE d.room_id = $1
                       AND d.channel_id = $2
                       AND d.target_member_id = $3
                       AND d.delivery_mode = 'pull'
                       AND d.status = 'queued'
                       AND NOT d.is_deleted
                       AND NOT m.is_deleted
                       AND ({selector})
                     ORDER BY m.seq ASC, d.insertion_order ASC"
                );
                let mut q = sqlx::query(&select_sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id);
                if !cleaned_ids.is_empty() {
                    q = q.bind(&cleaned_ids);
                }
                if let Some(seq) = up_to_seq {
                    q = q.bind(seq);
                }
                let rows = q.fetch_all(&mut *tx).await.map_err(map_sqlx_error)?;

                let mut acked_ids = Vec::with_capacity(rows.len());
                let mut last_event_id: Option<i64> = None;
                for row in &rows {
                    let did: String = row.get("id");
                    let mid: String = row.get("message_id");
                    let updated = sqlx::query(
                        "UPDATE deliveries
                         SET status = 'received',
                             received_at = $1,
                             updated_at = $1
                         WHERE room_id = $2
                           AND channel_id = $3
                           AND id = $4
                           AND delivery_mode = 'pull'
                           AND status = 'queued'
                           AND NOT is_deleted",
                    )
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&did)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    .rows_affected();
                    if updated == 1 {
                        let ev_id = append_room_event_pg_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            "delivery",
                            &did,
                            Some(&mid),
                            now,
                        )
                        .await?;
                        last_event_id = Some(ev_id);
                        acked_ids.push(did);
                    }
                }

                let event_id = match last_event_id {
                    Some(ev_id) => ev_id,
                    None => sqlx::query_scalar(
                        "SELECT COALESCE(MAX(event_id), 0)
                         FROM room_events
                         WHERE room_id = $1 AND channel_id = $2",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?,
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                if !acked_ids.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(AckMemberInboxResult {
                    acked_count: acked_ids.len(),
                    delivery_ids: acked_ids,
                    event_id,
                })
            }
        }
    }

    // -------------------- Member Context Queries --------------------

    pub async fn record_context_query(
        &self,
        query: &MemberContextQuery,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let provided = format_ts(query.provided_at);
                sqlx::query(
                    "INSERT INTO member_context_queries (id, room_id, channel_id, member_id, message_id, keyword, before_seq, after_seq, page_limit, provided_at, created_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&query.id)
                .bind(&query.room_id)
                .bind(&query.channel_id)
                .bind(&query.member_id)
                .bind(&query.message_id)
                .bind(&query.keyword)
                .bind(query.before_seq)
                .bind(query.after_seq)
                .bind(query.page_limit.clamp(1, 200))
                .bind(&provided)
                .bind(&provided)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                for (pos, mid) in query.message_ids.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO member_context_messages (room_id, query_id, message_id, position, channel_id, created_at)
                         VALUES (?, ?, ?, ?, ?, ?)",
                    )
                    .bind(&query.room_id)
                    .bind(&query.id)
                    .bind(mid)
                    .bind(pos as i64)
                    .bind(&query.channel_id)
                    .bind(&provided)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, &query.room_id, &query.channel_id).await?;
                sqlx::query(
                    "INSERT INTO member_context_queries (id, room_id, channel_id, member_id, message_id, keyword, before_seq, after_seq, page_limit, provided_at, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)",
                )
                .bind(&query.id)
                .bind(&query.room_id)
                .bind(&query.channel_id)
                .bind(&query.member_id)
                .bind(&query.message_id)
                .bind(&query.keyword)
                .bind(query.before_seq)
                .bind(query.after_seq)
                .bind(query.page_limit.clamp(1, 200) as i32)
                .bind(query.provided_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                for (pos, mid) in query.message_ids.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO member_context_messages (room_id, query_id, message_id, position, channel_id, created_at)
                         VALUES ($1, $2, $3, $4, $5, $6)",
                    )
                    .bind(&query.room_id)
                    .bind(&query.id)
                    .bind(mid)
                    .bind(pos as i32)
                    .bind(&query.channel_id)
                    .bind(query.provided_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }
}
