use std::collections::HashMap;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    CapabilityReference, Delivery, DeliveryStatus, MemberContextQuery, Message,
    MessageGroupMention, RoomEvent, SubmissionMethod,
};
use serde_json::Value;
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use super::{escape_like, format_ts, map_sqlx_error, parse_ts, MessageFilter, Storage};
use crate::pool::DbPool;

fn delivery_from_sqlite(row: &SqliteRow) -> Delivery {
    let status_raw: String = row.get("status");
    let method_raw: Option<String> = row.get("submission_method");
    let receipt_raw: Option<String> = row.get("receipt_metadata");
    Delivery {
        id: row.get("id"),
        target_member_id: row.get("target_member_id"),
        target_session_id: row.get("target_session_id"),
        client_message_id: row.get("client_message_id"),
        status: DeliveryStatus::parse(&status_raw).unwrap_or(DeliveryStatus::Unknown),
        updated_at: row
            .get::<Option<String>, _>("updated_at")
            .or_else(|| row.get::<Option<String>, _>("created_at"))
            .map(|s| parse_ts(&s))
            .unwrap_or_else(Utc::now),
        deleted_at: row
            .get::<Option<String>, _>("deleted_at")
            .map(|s| parse_ts(&s)),
        queued_at: row
            .get::<Option<String>, _>("queued_at")
            .map(|s| parse_ts(&s)),
        received_at: row
            .get::<Option<String>, _>("received_at")
            .map(|s| parse_ts(&s)),
        received_item_id: row.get("received_item_id"),
        received_turn_id: row.get("received_turn_id"),
        activation_attempted_at: row
            .get::<Option<String>, _>("activation_attempted_at")
            .map(|s| parse_ts(&s)),
        note: row.get("note"),
        queued_submission_id: row.get("queued_submission_id"),
        receipt: receipt_raw.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
        error: row.get("error"),
        submission_method: method_raw.as_deref().and_then(SubmissionMethod::parse),
        steered_turn_id: row.get("steered_turn_id"),
    }
}

fn delivery_from_pg(row: &PgRow) -> Delivery {
    let status_raw: String = row.get("status");
    let method_raw: Option<String> = row.get("submission_method");
    let receipt_raw: Option<String> = row.get("receipt_metadata");
    Delivery {
        id: row.get("id"),
        target_member_id: row.get("target_member_id"),
        target_session_id: row.get("target_session_id"),
        client_message_id: row.get("client_message_id"),
        status: DeliveryStatus::parse(&status_raw).unwrap_or(DeliveryStatus::Unknown),
        updated_at: row
            .get::<Option<DateTime<Utc>>, _>("updated_at")
            .or_else(|| row.get::<Option<DateTime<Utc>>, _>("created_at"))
            .unwrap_or_else(Utc::now),
        deleted_at: row.get("deleted_at"),
        queued_at: row.get("queued_at"),
        received_at: row.get("received_at"),
        received_item_id: row.get("received_item_id"),
        received_turn_id: row.get("received_turn_id"),
        activation_attempted_at: row.get("activation_attempted_at"),
        note: row.get("note"),
        queued_submission_id: row.get("queued_submission_id"),
        receipt: receipt_raw.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
        error: row.get("error"),
        submission_method: method_raw.as_deref().and_then(SubmissionMethod::parse),
        steered_turn_id: row.get("steered_turn_id"),
    }
}

fn parse_capabilities(raw: &str) -> Vec<CapabilityReference> {
    serde_json::from_str(raw).unwrap_or_default()
}

impl Storage {
    // -------------------- Messages --------------------

    pub async fn next_message_seq(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        let max_seq: Option<i64> = match &self.pool {
            DbPool::Sqlite(p) => sqlx::query_scalar(
                "SELECT MAX(seq) FROM messages WHERE room_id = ? AND channel_id = ?",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
            DbPool::Postgres(p) => sqlx::query_scalar(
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
        match &self.pool {
            DbPool::Sqlite(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM messages WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
            DbPool::Postgres(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM messages WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
        }
    }

    /// Insert a message and all of its mentions, group mentions, recipients, and deliveries
    /// atomically inside a single database transaction.
    pub async fn insert_message(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &Message,
    ) -> Result<(), DomainError> {
        let caps_json =
            serde_json::to_string(&message.capabilities).unwrap_or_else(|_| "[]".into());
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = p.begin().await.map_err(map_sqlx_error)?;
                let created_str = format_ts(message.created_at);
                sqlx::query(
                    "INSERT INTO messages (id, room_id, channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at, is_deleted)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
                )
                .bind(&message.id)
                .bind(room_id)
                .bind(channel_id)
                .bind(&message.sender_id)
                .bind(&message.reply_to_message_id)
                .bind(message.seq)
                .bind(&message.publication_id)
                .bind(&message.content)
                .bind(&caps_json)
                .bind(&created_str)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                for (pos, mid) in message.mentioned_member_ids.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO message_mentions (room_id, message_id, member_id, position, channel_id, created_at)
                         VALUES (?, ?, ?, ?, ?, ?)",
                    )
                    .bind(room_id)
                    .bind(&message.id)
                    .bind(mid)
                    .bind(pos as i64)
                    .bind(channel_id)
                    .bind(&created_str)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                for (pos, gm) in message.group_mentions.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO message_group_mentions (room_id, message_id, group_id, position, group_name, channel_id, created_at)
                         VALUES (?, ?, ?, ?, ?, ?, ?)",
                    )
                    .bind(room_id)
                    .bind(&message.id)
                    .bind(&gm.group_id)
                    .bind(pos as i64)
                    .bind(&gm.name)
                    .bind(channel_id)
                    .bind(&created_str)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                for (pos, rid) in message.recipient_ids.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO message_recipients (room_id, message_id, member_id, position, channel_id, created_at)
                         VALUES (?, ?, ?, ?, ?, ?)",
                    )
                    .bind(room_id)
                    .bind(&message.id)
                    .bind(rid)
                    .bind(pos as i64)
                    .bind(channel_id)
                    .bind(&created_str)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                for d in &message.deliveries {
                    d.validate_submission()?;
                    let receipt_json = d.receipt.as_ref().map(|v| v.to_string());
                    sqlx::query(
                        "INSERT INTO deliveries (id, room_id, channel_id, message_id, target_member_id, target_session_id, client_message_id, status, attempt_count, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, is_deleted)
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
                    )
                    .bind(&d.id)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&message.id)
                    .bind(&d.target_member_id)
                    .bind(&d.target_session_id)
                    .bind(&d.client_message_id)
                    .bind(d.status.as_str())
                    .bind(d.queued_at.map(format_ts))
                    .bind(d.received_at.map(format_ts))
                    .bind(&d.received_item_id)
                    .bind(&d.received_turn_id)
                    .bind(d.activation_attempted_at.map(format_ts))
                    .bind(&d.note)
                    .bind(&d.queued_submission_id)
                    .bind(receipt_json)
                    .bind(d.submission_method.map(|m| m.as_str()))
                    .bind(&d.steered_turn_id)
                    .bind(&d.error)
                    .bind(&created_str)
                    .bind(format_ts(d.updated_at))
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = p.begin().await.map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO messages (id, room_id, channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at, is_deleted)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, false)",
                )
                .bind(&message.id)
                .bind(room_id)
                .bind(channel_id)
                .bind(&message.sender_id)
                .bind(&message.reply_to_message_id)
                .bind(message.seq)
                .bind(&message.publication_id)
                .bind(&message.content)
                .bind(&caps_json)
                .bind(message.created_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                for (pos, mid) in message.mentioned_member_ids.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO message_mentions (room_id, message_id, member_id, position, channel_id, created_at)
                         VALUES ($1, $2, $3, $4, $5, $6)",
                    )
                    .bind(room_id)
                    .bind(&message.id)
                    .bind(mid)
                    .bind(pos as i32)
                    .bind(channel_id)
                    .bind(message.created_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                for (pos, gm) in message.group_mentions.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO message_group_mentions (room_id, message_id, group_id, position, group_name, channel_id, created_at)
                         VALUES ($1, $2, $3, $4, $5, $6, $7)",
                    )
                    .bind(room_id)
                    .bind(&message.id)
                    .bind(&gm.group_id)
                    .bind(pos as i32)
                    .bind(&gm.name)
                    .bind(channel_id)
                    .bind(message.created_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                for (pos, rid) in message.recipient_ids.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO message_recipients (room_id, message_id, member_id, position, channel_id, created_at)
                         VALUES ($1, $2, $3, $4, $5, $6)",
                    )
                    .bind(room_id)
                    .bind(&message.id)
                    .bind(rid)
                    .bind(pos as i32)
                    .bind(channel_id)
                    .bind(message.created_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                for d in &message.deliveries {
                    d.validate_submission()?;
                    let receipt_json = d.receipt.as_ref().map(|v| v.to_string());
                    sqlx::query(
                        "INSERT INTO deliveries (id, room_id, channel_id, message_id, target_member_id, target_session_id, client_message_id, status, attempt_count, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, is_deleted)
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 0, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, false)",
                    )
                    .bind(&d.id)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&message.id)
                    .bind(&d.target_member_id)
                    .bind(&d.target_session_id)
                    .bind(&d.client_message_id)
                    .bind(d.status.as_str())
                    .bind(d.queued_at)
                    .bind(d.received_at)
                    .bind(&d.received_item_id)
                    .bind(&d.received_turn_id)
                    .bind(d.activation_attempted_at)
                    .bind(&d.note)
                    .bind(&d.queued_submission_id)
                    .bind(receipt_json)
                    .bind(d.submission_method.map(|m| m.as_str()))
                    .bind(&d.steered_turn_id)
                    .bind(&d.error)
                    .bind(message.created_at)
                    .bind(d.updated_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    async fn hydrate_message_sqlite(
        &self,
        pool: &sqlx::SqlitePool,
        room_id: &str,
        channel_id: &str,
        row: &SqliteRow,
    ) -> Result<Message, DomainError> {
        let msg_id: String = row.get("id");
        let sender_id: String = row.get("publisher_id");
        let sender_name: String = sqlx::query_scalar(
            "SELECT name FROM members WHERE room_id = ? AND channel_id = ? AND id = ?",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&sender_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_error)?
        .unwrap_or_default();

        let mentioned_member_ids: Vec<String> = sqlx::query_scalar(
            "SELECT member_id FROM message_mentions WHERE room_id = ? AND channel_id = ? AND message_id = ? ORDER BY position ASC",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&msg_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_error)?;

        let gm_rows = sqlx::query(
            "SELECT group_id, group_name FROM message_group_mentions WHERE room_id = ? AND channel_id = ? AND message_id = ? ORDER BY position ASC",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&msg_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_error)?;
        let mentioned_group_ids: Vec<String> = gm_rows
            .iter()
            .map(|r| r.get::<String, _>("group_id"))
            .collect();
        let group_mentions: Vec<MessageGroupMention> = gm_rows
            .iter()
            .map(|r| MessageGroupMention {
                group_id: r.get("group_id"),
                name: r.get("group_name"),
            })
            .collect();

        let recipient_ids: Vec<String> = sqlx::query_scalar(
            "SELECT member_id FROM message_recipients WHERE room_id = ? AND channel_id = ? AND message_id = ? ORDER BY position ASC",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&msg_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_error)?;

        let delivery_rows = sqlx::query(
            "SELECT id, target_member_id, target_session_id, client_message_id, status, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, deleted_at
             FROM deliveries WHERE room_id = ? AND channel_id = ? AND message_id = ? ORDER BY rowid ASC",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&msg_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_error)?;

        let caps_raw: String = row.get("capabilities");
        let created_raw: String = row.get("created_at");
        Ok(Message {
            id: msg_id,
            publication_id: row.get("publication_id"),
            seq: row.get("seq"),
            sender_id,
            sender_name,
            content: row.get("content"),
            capabilities: parse_capabilities(&caps_raw),
            mentioned_member_ids,
            mentioned_group_ids,
            group_mentions,
            recipient_ids,
            reply_to_message_id: row.get("reply_to_message_id"),
            created_at: parse_ts(&created_raw),
            deliveries: delivery_rows.iter().map(delivery_from_sqlite).collect(),
        })
    }

    async fn hydrate_message_pg(
        &self,
        pool: &sqlx::PgPool,
        room_id: &str,
        channel_id: &str,
        row: &PgRow,
    ) -> Result<Message, DomainError> {
        let msg_id: String = row.get("id");
        let sender_id: String = row.get("publisher_id");
        let sender_name: String = sqlx::query_scalar(
            "SELECT name FROM members WHERE room_id = $1 AND channel_id = $2 AND id = $3",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&sender_id)
        .fetch_optional(pool)
        .await
        .map_err(map_sqlx_error)?
        .unwrap_or_default();

        let mentioned_member_ids: Vec<String> = sqlx::query_scalar(
            "SELECT member_id FROM message_mentions WHERE room_id = $1 AND channel_id = $2 AND message_id = $3 ORDER BY position ASC",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&msg_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_error)?;

        let gm_rows = sqlx::query(
            "SELECT group_id, group_name FROM message_group_mentions WHERE room_id = $1 AND channel_id = $2 AND message_id = $3 ORDER BY position ASC",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&msg_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_error)?;
        let mentioned_group_ids: Vec<String> = gm_rows
            .iter()
            .map(|r| r.get::<String, _>("group_id"))
            .collect();
        let group_mentions: Vec<MessageGroupMention> = gm_rows
            .iter()
            .map(|r| MessageGroupMention {
                group_id: r.get("group_id"),
                name: r.get("group_name"),
            })
            .collect();

        let recipient_ids: Vec<String> = sqlx::query_scalar(
            "SELECT member_id FROM message_recipients WHERE room_id = $1 AND channel_id = $2 AND message_id = $3 ORDER BY position ASC",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&msg_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_error)?;

        let delivery_rows = sqlx::query(
            "SELECT id, target_member_id, target_session_id, client_message_id, status, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, deleted_at
             FROM deliveries WHERE room_id = $1 AND channel_id = $2 AND message_id = $3 ORDER BY insertion_order ASC",
        )
        .bind(room_id)
        .bind(channel_id)
        .bind(&msg_id)
        .fetch_all(pool)
        .await
        .map_err(map_sqlx_error)?;

        let caps_raw: String = row.get("capabilities");
        Ok(Message {
            id: msg_id,
            publication_id: row.get("publication_id"),
            seq: row.get("seq"),
            sender_id,
            sender_name,
            content: row.get("content"),
            capabilities: parse_capabilities(&caps_raw),
            mentioned_member_ids,
            mentioned_group_ids,
            group_mentions,
            recipient_ids,
            reply_to_message_id: row.get("reply_to_message_id"),
            created_at: row.get("created_at"),
            deliveries: delivery_rows.iter().map(delivery_from_pg).collect(),
        })
    }

    pub async fn find_message(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
    ) -> Result<Option<Message>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        self.hydrate_message_sqlite(p, room_id, channel_id, &r)
                            .await?,
                    )),
                    None => Ok(None),
                }
            }
            DbPool::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        self.hydrate_message_pg(p, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    pub async fn find_message_by_seq(
        &self,
        room_id: &str,
        channel_id: &str,
        seq: i64,
    ) -> Result<Option<Message>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND seq = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(seq)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        self.hydrate_message_sqlite(p, room_id, channel_id, &r)
                            .await?,
                    )),
                    None => Ok(None),
                }
            }
            DbPool::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND seq = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(seq)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        self.hydrate_message_pg(p, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    pub async fn find_publication(
        &self,
        room_id: &str,
        channel_id: &str,
        publisher_id: &str,
        publication_id: &str,
    ) -> Result<Option<Message>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND publisher_id = ? AND publication_id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        self.hydrate_message_sqlite(p, room_id, channel_id, &r)
                            .await?,
                    )),
                    None => Ok(None),
                }
            }
            DbPool::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND publisher_id = $3 AND publication_id = $4 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        self.hydrate_message_pg(p, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    /// Advanced message window query supporting `member_id`, literal `keyword` (`LIKE ... ESCAPE '\'`),
    /// `before_seq`, `after_seq`, `since`, `until`, and bounded `limit` (1..=200).
    pub async fn select_message_window(
        &self,
        room_id: &str,
        channel_id: &str,
        filter: &MessageFilter,
    ) -> Result<Vec<Message>, DomainError> {
        let limit = filter.normalized_limit();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                ];
                let mut binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                if let Some(mid) = &filter.member_id {
                    clauses.push(
                        "(m.publisher_id = ? OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = ?))"
                            .to_string(),
                    );
                    binds.push(BindValue::Text(mid.clone()));
                    binds.push(BindValue::Text(mid.clone()));
                }
                if let Some(kw) = &filter.keyword {
                    if !kw.is_empty() {
                        clauses.push("LOWER(m.content) LIKE ? ESCAPE '\\'".to_string());
                        binds.push(BindValue::Text(format!(
                            "%{}%",
                            escape_like(&kw.to_lowercase())
                        )));
                    }
                }
                if let Some(bseq) = filter.before_seq {
                    clauses.push("m.seq < ?".to_string());
                    binds.push(BindValue::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    clauses.push("m.seq > ?".to_string());
                    binds.push(BindValue::I64(aseq));
                }
                if let Some(since) = filter.since {
                    clauses.push("m.created_at >= ?".to_string());
                    binds.push(BindValue::Text(format_ts(since)));
                }
                if let Some(until) = filter.until {
                    clauses.push("m.created_at <= ?".to_string());
                    binds.push(BindValue::Text(format_ts(until)));
                }
                let sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT ?",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        BindValue::Text(s) => q.bind(s),
                        BindValue::I64(n) => q.bind(*n),
                    };
                }
                q = q.bind(limit);
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                let mut out = Vec::with_capacity(rows.len());
                for r in rows.iter().rev() {
                    out.push(
                        self.hydrate_message_sqlite(p, room_id, channel_id, r)
                            .await?,
                    );
                }
                Ok(out)
            }
            DbPool::Postgres(p) => {
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                ];
                let mut binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                if let Some(mid) = &filter.member_id {
                    let p1 = next_param();
                    let p2 = next_param();
                    clauses.push(format!(
                        "(m.publisher_id = {p1} OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = {p2}))"
                    ));
                    binds.push(PgBind::Text(mid.clone()));
                    binds.push(PgBind::Text(mid.clone()));
                }
                if let Some(kw) = &filter.keyword {
                    if !kw.is_empty() {
                        let p1 = next_param();
                        clauses.push(format!("LOWER(m.content) LIKE {p1} ESCAPE '\\'"));
                        binds.push(PgBind::Text(format!(
                            "%{}%",
                            escape_like(&kw.to_lowercase())
                        )));
                    }
                }
                if let Some(bseq) = filter.before_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq < {p1}"));
                    binds.push(PgBind::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq > {p1}"));
                    binds.push(PgBind::I64(aseq));
                }
                if let Some(since) = filter.since {
                    let p1 = next_param();
                    clauses.push(format!("m.created_at >= {p1}"));
                    binds.push(PgBind::Ts(since));
                }
                if let Some(until) = filter.until {
                    let p1 = next_param();
                    clauses.push(format!("m.created_at <= {p1}"));
                    binds.push(PgBind::Ts(until));
                }
                let limit_p = next_param();
                let sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT {limit_p}",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        PgBind::Text(s) => q.bind(s),
                        PgBind::I64(n) => q.bind(*n),
                        PgBind::Ts(dt) => q.bind(*dt),
                    };
                }
                q = q.bind(limit);
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                let mut out = Vec::with_capacity(rows.len());
                for r in rows.iter().rev() {
                    out.push(self.hydrate_message_pg(p, room_id, channel_id, r).await?);
                }
                Ok(out)
            }
        }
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
                sqlx::query(
                    "UPDATE messages SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(format_ts(deleted_at))
                .bind(format_ts(deleted_at))
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(p)
                .await
                .map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                sqlx::query(
                    "UPDATE messages SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(p)
                .await
                .map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    // -------------------- Deliveries --------------------

    pub async fn update_delivery(
        &self,
        room_id: &str,
        channel_id: &str,
        delivery: &Delivery,
    ) -> Result<(), DomainError> {
        delivery.validate_submission()?;
        let receipt_json = delivery.receipt.as_ref().map(|v| v.to_string());
        match &self.pool {
            DbPool::Sqlite(p) => {
                sqlx::query(
                    "UPDATE deliveries SET status = ?, queued_at = ?, received_at = ?, received_item_id = ?, received_turn_id = ?, activation_attempted_at = ?, note = ?, queued_submission_id = ?, receipt_metadata = ?, submission_method = ?, steered_turn_id = ?, error = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(delivery.status.as_str())
                .bind(delivery.queued_at.map(format_ts))
                .bind(delivery.received_at.map(format_ts))
                .bind(&delivery.received_item_id)
                .bind(&delivery.received_turn_id)
                .bind(delivery.activation_attempted_at.map(format_ts))
                .bind(&delivery.note)
                .bind(&delivery.queued_submission_id)
                .bind(receipt_json)
                .bind(delivery.submission_method.map(|m| m.as_str()))
                .bind(&delivery.steered_turn_id)
                .bind(&delivery.error)
                .bind(format_ts(delivery.updated_at))
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery.id)
                .execute(p)
                .await
                .map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                sqlx::query(
                    "UPDATE deliveries SET status = $1, queued_at = $2, received_at = $3, received_item_id = $4, received_turn_id = $5, activation_attempted_at = $6, note = $7, queued_submission_id = $8, receipt_metadata = $9, submission_method = $10, steered_turn_id = $11, error = $12, updated_at = $13
                     WHERE room_id = $14 AND channel_id = $15 AND id = $16",
                )
                .bind(delivery.status.as_str())
                .bind(delivery.queued_at)
                .bind(delivery.received_at)
                .bind(&delivery.received_item_id)
                .bind(&delivery.received_turn_id)
                .bind(delivery.activation_attempted_at)
                .bind(&delivery.note)
                .bind(&delivery.queued_submission_id)
                .bind(receipt_json)
                .bind(delivery.submission_method.map(|m| m.as_str()))
                .bind(&delivery.steered_turn_id)
                .bind(&delivery.error)
                .bind(delivery.updated_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery.id)
                .execute(p)
                .await
                .map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    pub async fn count_active_deliveries(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM deliveries
                 WHERE room_id = ? AND channel_id = ? AND is_deleted = 0 AND status IN ('pending', 'submitting', 'queued')",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
            DbPool::Postgres(p) => sqlx::query_scalar(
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
        match &self.pool {
            DbPool::Sqlite(p) => {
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
            DbPool::Postgres(p) => {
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

    pub async fn list_channel_message_heads(
        &self,
    ) -> Result<Vec<(String, String, i64)>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT room_id, channel_id, MAX(seq) AS latest_seq
                     FROM messages WHERE is_deleted = 0
                     GROUP BY room_id, channel_id",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id"), r.get("latest_seq")))
                    .collect())
            }
            DbPool::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT room_id, channel_id, MAX(seq) AS latest_seq
                     FROM messages WHERE NOT is_deleted
                     GROUP BY room_id, channel_id",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id"), r.get("latest_seq")))
                    .collect())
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
            DbPool::Sqlite(p) => Ok(sqlx::query(
                "UPDATE deliveries SET is_deleted = 1, deleted_at = ?, updated_at = ?
                 WHERE room_id = ? AND channel_id = ? AND message_id = ? AND is_deleted = 0 AND status IN ('pending', 'submitting', 'queued')",
            )
            .bind(format_ts(at))
            .bind(format_ts(at))
            .bind(room_id)
            .bind(channel_id)
            .bind(message_id)
            .execute(p)
            .await
            .map_err(map_sqlx_error)?
            .rows_affected()),
            DbPool::Postgres(p) => Ok(sqlx::query(
                "UPDATE deliveries SET is_deleted = true, deleted_at = $1, updated_at = $1
                 WHERE room_id = $2 AND channel_id = $3 AND message_id = $4 AND NOT is_deleted AND status IN ('pending', 'submitting', 'queued')",
            )
            .bind(at)
            .bind(room_id)
            .bind(channel_id)
            .bind(message_id)
            .execute(p)
            .await
            .map_err(map_sqlx_error)?
            .rows_affected()),
        }
    }

    // -------------------- Room Events --------------------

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
                let res = sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(kind)
                .bind(entity_id)
                .bind(message_id)
                .bind(format_ts(now))
                .execute(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(res.last_insert_rowid())
            }
            DbPool::Postgres(p) => {
                let id: i64 = sqlx::query_scalar(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6) RETURNING event_id",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(kind)
                .bind(entity_id)
                .bind(message_id)
                .bind(now)
                .fetch_one(p)
                .await
                .map_err(map_sqlx_error)?;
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
        let bounded = limit.clamp(1, 200);
        match &self.pool {
            DbPool::Sqlite(p) => {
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
            DbPool::Postgres(p) => {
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
        let max_id: Option<i64> = match &self.pool {
            DbPool::Sqlite(p) => sqlx::query_scalar(
                "SELECT MAX(event_id) FROM room_events WHERE room_id = ? AND channel_id = ?",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
            DbPool::Postgres(p) => sqlx::query_scalar(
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
        let exists: Option<i64> = match &self.pool {
            DbPool::Sqlite(p) => sqlx::query_scalar(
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
            DbPool::Postgres(p) => sqlx::query_scalar(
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
        let exists: Option<i64> = match &self.pool {
            DbPool::Sqlite(p) => sqlx::query_scalar(
                "SELECT 1 FROM room_events WHERE room_id = ? AND event_id = ? LIMIT 1",
            )
            .bind(room_id)
            .bind(event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
            DbPool::Postgres(p) => sqlx::query_scalar(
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

    // -------------------- Member Context Queries --------------------

    pub async fn record_context_query(
        &self,
        query: &MemberContextQuery,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = p.begin().await.map_err(map_sqlx_error)?;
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
                let mut tx = p.begin().await.map_err(map_sqlx_error)?;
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

enum BindValue {
    Text(String),
    I64(i64),
}

enum PgBind {
    Text(String),
    I64(i64),
    Ts(DateTime<Utc>),
}
