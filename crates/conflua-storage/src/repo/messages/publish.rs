use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::Message;
use sqlx::Row;

use super::helpers::{
    append_room_event_pg_conn, append_room_event_sqlite_conn, hydrate_message_pg_conn,
    hydrate_message_sqlite_conn, insert_message_pg_conn, insert_message_sqlite_conn,
    require_active_channel_pg_conn, require_active_channel_sqlite_conn,
};
use super::{validate_publication_replay, PublishOutcome};
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg};
use crate::repo::{format_ts, map_sqlx_error, PoolRef, Storage};

impl Storage {
    pub async fn next_message_seq(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        let max_seq: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT MAX(seq) FROM messages WHERE room_id = ? AND channel_id = ?",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT MAX(seq) FROM messages WHERE room_id = $1 AND channel_id = $2",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(max_seq.unwrap_or(0) + 1)
    }

    pub async fn count_messages(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM messages WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM messages WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
        }
    }

    async fn publish_message_inner(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &mut Message,
        require_active: bool,
    ) -> Result<PublishOutcome, DomainError> {
        if message.sender_channel_id.as_deref() == Some(channel_id) {
            message.sender_channel_id = None;
            message.sender_channel_name = None;
        }
        for d in &message.deliveries {
            d.validate_submission()?;
        }
        let event_at = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                if require_active {
                    require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                }
                if let Some(pub_id) = message.publication_id.as_deref() {
                    let existing_row = sqlx::query(
                        "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at, is_deleted
                         FROM messages
                         WHERE room_id = ? AND channel_id = ? AND publisher_id = ? AND publication_id = ?
                         ORDER BY is_deleted ASC, seq DESC LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&message.sender_id)
                    .bind(pub_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    if let Some(row) = existing_row {
                        let is_deleted: i64 = row.get("is_deleted");
                        if is_deleted != 0 {
                            return Err(DomainError::conflict(
                                "publication_cleared",
                                "该发布记录已清空，请使用新的发布标识",
                            ));
                        }
                        let existing =
                            hydrate_message_sqlite_conn(&mut tx, room_id, channel_id, &row).await?;
                        validate_publication_replay(
                            &existing,
                            &message.content,
                            &message.mentioned_member_ids,
                            &message.mentioned_group_ids,
                            message.reply_to_message_id.as_deref(),
                            &message.capabilities,
                        )?;
                        tx.commit().await.map_err(map_sqlx_error)?;
                        return Ok(PublishOutcome::Existing(existing));
                    }
                }

                if require_active {
                    if let Some(ref reply_id) = message.reply_to_message_id {
                        let exists: Option<i64> = sqlx::query_scalar(
                            "SELECT 1 FROM messages WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0 LIMIT 1",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(reply_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        if exists.is_none() {
                            return Err(DomainError::invalid_input(
                                "reply_message_not_found",
                                "引用的消息不存在",
                            ));
                        }
                    }
                }

                let max_seq: Option<i64> = sqlx::query_scalar(
                    "SELECT MAX(seq) FROM messages WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                message.seq = max_seq.unwrap_or(0) + 1;

                insert_message_sqlite_conn(&mut tx, room_id, channel_id, message).await?;
                append_room_event_sqlite_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "message",
                    &message.id,
                    Some(&message.id),
                    event_at,
                )
                .await?;
                for d in &message.deliveries {
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &d.id,
                        Some(&message.id),
                        event_at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(PublishOutcome::Created(message.clone()))
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                if require_active {
                    require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                }
                if let Some(pub_id) = message.publication_id.as_deref() {
                    let existing_row = sqlx::query(
                        "SELECT id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at, is_deleted
                         FROM messages
                         WHERE room_id = $1 AND channel_id = $2 AND publisher_id = $3 AND publication_id = $4
                         ORDER BY is_deleted ASC, seq DESC LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&message.sender_id)
                    .bind(pub_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    if let Some(row) = existing_row {
                        let is_deleted: bool = row.get("is_deleted");
                        if is_deleted {
                            return Err(DomainError::conflict(
                                "publication_cleared",
                                "该发布记录已清空，请使用新的发布标识",
                            ));
                        }
                        let existing =
                            hydrate_message_pg_conn(&mut tx, room_id, channel_id, &row).await?;
                        validate_publication_replay(
                            &existing,
                            &message.content,
                            &message.mentioned_member_ids,
                            &message.mentioned_group_ids,
                            message.reply_to_message_id.as_deref(),
                            &message.capabilities,
                        )?;
                        tx.commit().await.map_err(map_sqlx_error)?;
                        return Ok(PublishOutcome::Existing(existing));
                    }
                }

                if require_active {
                    if let Some(ref reply_id) = message.reply_to_message_id {
                        let exists: Option<i64> = sqlx::query_scalar(
                            "SELECT 1::bigint FROM messages WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted LIMIT 1",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(reply_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        if exists.is_none() {
                            return Err(DomainError::invalid_input(
                                "reply_message_not_found",
                                "引用的消息不存在",
                            ));
                        }
                    }
                }

                let max_seq: Option<i64> = sqlx::query_scalar(
                    "SELECT MAX(seq) FROM messages WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                message.seq = max_seq.unwrap_or(0) + 1;

                insert_message_pg_conn(&mut tx, room_id, channel_id, message).await?;
                append_room_event_pg_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "message",
                    &message.id,
                    Some(&message.id),
                    event_at,
                )
                .await?;
                for d in &message.deliveries {
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &d.id,
                        Some(&message.id),
                        event_at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(PublishOutcome::Created(message.clone()))
            }
        }
    }

    /// Atomically lock the target channel, check `publication_id` idempotency, allocate
    /// `MAX(seq) + 1`, insert the message with mentions/recipients/deliveries, and append the
    /// `room_events` rows (`message` + initial `delivery` events) — all inside a single transaction.
    pub async fn publish_message_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &mut Message,
    ) -> Result<PublishOutcome, DomainError> {
        self.publish_message_inner(room_id, channel_id, message, false)
            .await
    }

    /// Same as [`Self::publish_message_atomic`] while enforcing inside the channel-locked
    /// transaction that the channel is active (not archived/deleted) and any `reply_to_message_id`
    /// still exists.
    pub async fn publish_message_active_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &mut Message,
    ) -> Result<PublishOutcome, DomainError> {
        self.publish_message_inner(room_id, channel_id, message, true)
            .await
    }

    /// Insert a message and all of its mentions, group mentions, recipients, and deliveries
    /// atomically inside a single channel-locked database transaction.
    pub async fn insert_message(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &Message,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                insert_message_sqlite_conn(&mut tx, room_id, channel_id, message).await?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                insert_message_pg_conn(&mut tx, room_id, channel_id, message).await?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    /// Atomically soft-delete a message, soft-delete all of its deliveries, and append a
    /// `'message_deleted'` room event — aligned with `application/messages/service.py::delete_message`.
    pub async fn delete_message_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let ts = format_ts(deleted_at);
                let affected = sqlx::query(
                    "UPDATE messages SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if affected == 0 {
                    return Err(DomainError::not_found("message_not_found", "消息不存在"));
                }
                sqlx::query(
                    "UPDATE deliveries SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND message_id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                append_room_event_sqlite_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "message_deleted",
                    message_id,
                    Some(message_id),
                    deleted_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let affected = sqlx::query(
                    "UPDATE messages SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if affected == 0 {
                    return Err(DomainError::not_found("message_not_found", "消息不存在"));
                }
                sqlx::query(
                    "UPDATE deliveries SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND message_id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                append_room_event_pg_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "message_deleted",
                    message_id,
                    Some(message_id),
                    deleted_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
            }
        }
        Ok(())
    }

    pub async fn mark_message_deleted(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "UPDATE messages SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(format_ts(deleted_at))
                .bind(format_ts(deleted_at))
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                sqlx::query(
                    "UPDATE messages SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    // -------------------- Deliveries --------------------
}
