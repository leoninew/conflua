use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    CapabilityReference, Delivery, DeliveryMode, DeliveryStatus, Message, MessageGroupMention,
    SubmissionMethod,
};
use serde_json::Value;
use sqlx::{postgres::PgRow, sqlite::SqliteRow, PgConnection, Row, SqliteConnection};

use super::filter::sqlite_placeholders;
use crate::repo::{format_ts, map_sqlx_error, parse_ts};

pub(super) fn delivery_from_sqlite(row: &SqliteRow) -> Delivery {
    let status_raw: String = row.get("status");
    let method_raw: Option<String> = row.get("submission_method");
    let receipt_raw: Option<String> = row.get("receipt_metadata");
    let mode_raw: String = row.get("delivery_mode");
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
        delivery_mode: DeliveryMode::parse(&mode_raw).unwrap_or(DeliveryMode::Push),
    }
}

pub(super) fn delivery_from_pg(row: &PgRow) -> Delivery {
    let status_raw: String = row.get("status");
    let method_raw: Option<String> = row.get("submission_method");
    let receipt_raw: Option<String> = row.get("receipt_metadata");
    let mode_raw: String = row.get("delivery_mode");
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
        delivery_mode: DeliveryMode::parse(&mode_raw).unwrap_or(DeliveryMode::Push),
    }
}

pub(super) fn parse_capabilities(raw: &str) -> Vec<CapabilityReference> {
    serde_json::from_str(raw).unwrap_or_default()
}

pub(super) fn parse_message_kind(raw: &str) -> conflua_domain::models::MessageKind {
    conflua_domain::models::MessageKind::parse(raw)
        .unwrap_or(conflua_domain::models::MessageKind::Chat)
}

pub(super) fn parse_direct_meta(
    raw: Option<&str>,
) -> Option<conflua_domain::models::DirectMessageMeta> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty())?;
    serde_json::from_str::<conflua_domain::models::DirectMessageMeta>(trimmed).ok()
}

pub(in crate::repo) async fn insert_message_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    message: &Message,
) -> Result<(), DomainError> {
    let caps_json = serde_json::to_string(&message.capabilities).unwrap_or_else(|_| "[]".into());
    let meta_json = message
        .direct_meta
        .as_ref()
        .and_then(|meta| serde_json::to_string(meta).ok());
    let created_str = format_ts(message.created_at);
    let sender_channel_id = message.sender_channel_id.as_deref().unwrap_or(channel_id);
    sqlx::query(
        "INSERT INTO messages (id, room_id, channel_id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at, is_deleted)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
    )
    .bind(&message.id)
    .bind(room_id)
    .bind(channel_id)
    .bind(sender_channel_id)
    .bind(&message.sender_id)
    .bind(&message.reply_to_message_id)
    .bind(message.seq)
    .bind(&message.publication_id)
    .bind(&message.content)
    .bind(&caps_json)
    .bind(message.message_kind.as_str())
    .bind(&meta_json)
    .bind(&created_str)
    .execute(&mut *conn)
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
        .execute(&mut *conn)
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
        .execute(&mut *conn)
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
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_error)?;
    }

    for d in &message.deliveries {
        d.validate_submission()?;
        let receipt_json = d.receipt.as_ref().map(|v| v.to_string());
        sqlx::query(
            "INSERT INTO deliveries (id, room_id, channel_id, message_id, target_member_id, target_session_id, client_message_id, status, delivery_mode, attempt_count, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, is_deleted)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
        )
        .bind(&d.id)
        .bind(room_id)
        .bind(channel_id)
        .bind(&message.id)
        .bind(&d.target_member_id)
        .bind(&d.target_session_id)
        .bind(&d.client_message_id)
        .bind(d.status.as_str())
        .bind(d.delivery_mode.as_str())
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
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_error)?;
    }
    Ok(())
}

pub(in crate::repo) async fn insert_message_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    message: &Message,
) -> Result<(), DomainError> {
    let caps_json = serde_json::to_string(&message.capabilities).unwrap_or_else(|_| "[]".into());
    let meta_json = message
        .direct_meta
        .as_ref()
        .and_then(|meta| serde_json::to_string(meta).ok());
    let sender_channel_id = message.sender_channel_id.as_deref().unwrap_or(channel_id);
    sqlx::query(
        "INSERT INTO messages (id, room_id, channel_id, sender_channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, message_kind, meta_json, created_at, is_deleted)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, false)",
    )
    .bind(&message.id)
    .bind(room_id)
    .bind(channel_id)
    .bind(sender_channel_id)
    .bind(&message.sender_id)
    .bind(&message.reply_to_message_id)
    .bind(message.seq)
    .bind(&message.publication_id)
    .bind(&message.content)
    .bind(&caps_json)
    .bind(message.message_kind.as_str())
    .bind(&meta_json)
    .bind(message.created_at)
    .execute(&mut *conn)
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
        .execute(&mut *conn)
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
        .execute(&mut *conn)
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
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_error)?;
    }

    for d in &message.deliveries {
        d.validate_submission()?;
        let receipt_json = d.receipt.as_ref().map(|v| v.to_string());
        sqlx::query(
            "INSERT INTO deliveries (id, room_id, channel_id, message_id, target_member_id, target_session_id, client_message_id, status, delivery_mode, attempt_count, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, is_deleted)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 0, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, false)",
        )
        .bind(&d.id)
        .bind(room_id)
        .bind(channel_id)
        .bind(&message.id)
        .bind(&d.target_member_id)
        .bind(&d.target_session_id)
        .bind(&d.client_message_id)
        .bind(d.status.as_str())
        .bind(d.delivery_mode.as_str())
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
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_error)?;
    }
    Ok(())
}

pub(super) async fn update_delivery_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    delivery: &Delivery,
) -> Result<(), DomainError> {
    let receipt_json = delivery.receipt.as_ref().map(|v| v.to_string());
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
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    Ok(())
}

pub(super) async fn update_delivery_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    delivery: &Delivery,
) -> Result<(), DomainError> {
    let receipt_json = delivery.receipt.as_ref().map(|v| v.to_string());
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
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    Ok(())
}

pub(in crate::repo) async fn append_room_event_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    kind: &str,
    entity_id: &str,
    message_id: Option<&str>,
    at: DateTime<Utc>,
) -> Result<i64, DomainError> {
    let res = sqlx::query(
        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(kind)
    .bind(entity_id)
    .bind(message_id)
    .bind(format_ts(at))
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    Ok(res.last_insert_rowid())
}

pub(in crate::repo) async fn append_room_event_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    kind: &str,
    entity_id: &str,
    message_id: Option<&str>,
    at: DateTime<Utc>,
) -> Result<i64, DomainError> {
    sqlx::query_scalar(
        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING event_id",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(kind)
    .bind(entity_id)
    .bind(message_id)
    .bind(at)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_error)
}

pub(super) const SQLITE_BATCH_IN_CHUNK_SIZE: usize = 500;

pub(super) async fn hydrate_messages_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    rows: &[&SqliteRow],
) -> Result<Vec<Message>, DomainError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let mut msg_ids: Vec<String> = Vec::with_capacity(rows.len());
    let mut seen_msg_ids: HashSet<String> = HashSet::with_capacity(rows.len());
    let mut has_duplicate_msg_ids = false;
    let mut sender_pairs: Vec<(String, String)> = Vec::new();
    let mut seen_sender_pairs: HashSet<(String, String)> = HashSet::new();
    let mut cross_channel_ids: Vec<String> = Vec::new();
    let mut seen_cross_channel_ids: HashSet<String> = HashSet::new();

    for row in rows {
        let msg_id: String = row.get("id");
        if seen_msg_ids.insert(msg_id.clone()) {
            msg_ids.push(msg_id);
        } else {
            has_duplicate_msg_ids = true;
        }
        let sender_channel_id: String = row.get("sender_channel_id");
        let sender_id: String = row.get("publisher_id");
        if seen_sender_pairs.insert((sender_channel_id.clone(), sender_id.clone())) {
            sender_pairs.push((sender_channel_id.clone(), sender_id));
        }
        if sender_channel_id != channel_id
            && seen_cross_channel_ids.insert(sender_channel_id.clone())
        {
            cross_channel_ids.push(sender_channel_id);
        }
    }

    // 1. Batch-load sender display names by (room_id, sender_channel_id, publisher_id)
    // including soft-deleted members so historical messages keep their sender names.
    let mut sender_names: HashMap<(String, String), String> =
        HashMap::with_capacity(sender_pairs.len());
    for chunk in sender_pairs.chunks(SQLITE_BATCH_IN_CHUNK_SIZE / 2) {
        let tuples = vec!["(?, ?)"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT channel_id, id, name FROM members
             WHERE room_id = ? AND (channel_id, id) IN (VALUES {tuples})"
        );
        let mut q = sqlx::query(&sql).bind(room_id);
        for (sc_id, sid) in chunk {
            q = q.bind(sc_id).bind(sid);
        }
        let member_rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
        for r in member_rows {
            sender_names.insert((r.get("channel_id"), r.get("id")), r.get("name"));
        }
    }

    // 1b. Batch-load source channel names only when cross-channel messages are present
    // (including archived and soft-deleted channels).
    let mut channel_names: HashMap<String, String> =
        HashMap::with_capacity(cross_channel_ids.len());
    for chunk in cross_channel_ids.chunks(SQLITE_BATCH_IN_CHUNK_SIZE) {
        let sql = format!(
            "SELECT id, name FROM channels WHERE room_id = ? AND id IN ({})",
            sqlite_placeholders(chunk.len())
        );
        let mut q = sqlx::query(&sql).bind(room_id);
        for cid in chunk {
            q = q.bind(cid);
        }
        let ch_rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
        for r in ch_rows {
            channel_names.insert(r.get("id"), r.get("name"));
        }
    }

    // 2. Batch-load member mentions ordered by position ASC
    let mut mentions_map: HashMap<String, Vec<String>> = HashMap::with_capacity(msg_ids.len());
    for chunk in msg_ids.chunks(SQLITE_BATCH_IN_CHUNK_SIZE) {
        let sql = format!(
            "SELECT message_id, member_id FROM message_mentions
             WHERE room_id = ? AND channel_id = ? AND message_id IN ({})
             ORDER BY position ASC",
            sqlite_placeholders(chunk.len())
        );
        let mut q = sqlx::query(&sql).bind(room_id).bind(channel_id);
        for mid in chunk {
            q = q.bind(mid);
        }
        let mention_rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
        for r in mention_rows {
            let mid: String = r.get("message_id");
            let member_id: String = r.get("member_id");
            mentions_map.entry(mid).or_default().push(member_id);
        }
    }

    // 3. Batch-load group mentions ordered by position ASC
    let mut group_ids_map: HashMap<String, Vec<String>> = HashMap::with_capacity(msg_ids.len());
    let mut group_mentions_map: HashMap<String, Vec<MessageGroupMention>> =
        HashMap::with_capacity(msg_ids.len());
    for chunk in msg_ids.chunks(SQLITE_BATCH_IN_CHUNK_SIZE) {
        let sql = format!(
            "SELECT message_id, group_id, group_name FROM message_group_mentions
             WHERE room_id = ? AND channel_id = ? AND message_id IN ({})
             ORDER BY position ASC",
            sqlite_placeholders(chunk.len())
        );
        let mut q = sqlx::query(&sql).bind(room_id).bind(channel_id);
        for mid in chunk {
            q = q.bind(mid);
        }
        let gm_rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
        for r in gm_rows {
            let mid: String = r.get("message_id");
            let gid: String = r.get("group_id");
            let gname: String = r.get("group_name");
            group_ids_map
                .entry(mid.clone())
                .or_default()
                .push(gid.clone());
            group_mentions_map
                .entry(mid)
                .or_default()
                .push(MessageGroupMention {
                    group_id: gid,
                    name: gname,
                });
        }
    }

    // 4. Batch-load recipients ordered by position ASC
    let mut recipients_map: HashMap<String, Vec<String>> = HashMap::with_capacity(msg_ids.len());
    for chunk in msg_ids.chunks(SQLITE_BATCH_IN_CHUNK_SIZE) {
        let sql = format!(
            "SELECT message_id, member_id FROM message_recipients
             WHERE room_id = ? AND channel_id = ? AND message_id IN ({})
             ORDER BY position ASC",
            sqlite_placeholders(chunk.len())
        );
        let mut q = sqlx::query(&sql).bind(room_id).bind(channel_id);
        for mid in chunk {
            q = q.bind(mid);
        }
        let recipient_rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
        for r in recipient_rows {
            let mid: String = r.get("message_id");
            let member_id: String = r.get("member_id");
            recipients_map.entry(mid).or_default().push(member_id);
        }
    }

    // 5. Batch-load deliveries ordered by rowid ASC
    let mut deliveries_map: HashMap<String, Vec<Delivery>> = HashMap::with_capacity(msg_ids.len());
    for chunk in msg_ids.chunks(SQLITE_BATCH_IN_CHUNK_SIZE) {
        let sql = format!(
            "SELECT message_id, id, target_member_id, target_session_id, client_message_id, status, delivery_mode, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, deleted_at
             FROM deliveries
             WHERE room_id = ? AND channel_id = ? AND message_id IN ({})
             ORDER BY rowid ASC",
            sqlite_placeholders(chunk.len())
        );
        let mut q = sqlx::query(&sql).bind(room_id).bind(channel_id);
        for mid in chunk {
            q = q.bind(mid);
        }
        let delivery_rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
        for r in &delivery_rows {
            let mid: String = r.get("message_id");
            deliveries_map
                .entry(mid)
                .or_default()
                .push(delivery_from_sqlite(r));
        }
    }

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let msg_id: String = row.get("id");
        let raw_sender_channel_id: String = row.get("sender_channel_id");
        let sender_id: String = row.get("publisher_id");
        let sender_name = sender_names
            .get(&(raw_sender_channel_id.clone(), sender_id.clone()))
            .cloned()
            .unwrap_or_default();
        let (sender_channel_id, sender_channel_name) = if raw_sender_channel_id != channel_id {
            let name = channel_names.get(&raw_sender_channel_id).cloned();
            (Some(raw_sender_channel_id), name)
        } else {
            (None, None)
        };
        let (mentioned_member_ids, mentioned_group_ids, group_mentions, recipient_ids, deliveries) =
            if has_duplicate_msg_ids {
                (
                    mentions_map.get(&msg_id).cloned().unwrap_or_default(),
                    group_ids_map.get(&msg_id).cloned().unwrap_or_default(),
                    group_mentions_map.get(&msg_id).cloned().unwrap_or_default(),
                    recipients_map.get(&msg_id).cloned().unwrap_or_default(),
                    deliveries_map.get(&msg_id).cloned().unwrap_or_default(),
                )
            } else {
                (
                    mentions_map.remove(&msg_id).unwrap_or_default(),
                    group_ids_map.remove(&msg_id).unwrap_or_default(),
                    group_mentions_map.remove(&msg_id).unwrap_or_default(),
                    recipients_map.remove(&msg_id).unwrap_or_default(),
                    deliveries_map.remove(&msg_id).unwrap_or_default(),
                )
            };
        let caps_raw: String = row.get("capabilities");
        let kind_raw: String = row.get("message_kind");
        let meta_raw: Option<String> = row.get("meta_json");
        let created_raw: String = row.get("created_at");
        out.push(Message {
            id: msg_id,
            publication_id: row.get("publication_id"),
            seq: row.get("seq"),
            sender_id,
            sender_name,
            sender_channel_id,
            sender_channel_name,
            content: row.get("content"),
            capabilities: parse_capabilities(&caps_raw),
            mentioned_member_ids,
            mentioned_group_ids,
            group_mentions,
            recipient_ids,
            reply_to_message_id: row.get("reply_to_message_id"),
            created_at: parse_ts(&created_raw),
            deliveries,
            message_kind: parse_message_kind(&kind_raw),
            direct_meta: parse_direct_meta(meta_raw.as_deref()),
        });
    }
    Ok(out)
}

pub(super) async fn hydrate_message_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    row: &SqliteRow,
) -> Result<Message, DomainError> {
    let mut hydrated = hydrate_messages_sqlite_conn(conn, room_id, channel_id, &[row]).await?;
    Ok(hydrated.remove(0))
}

pub(super) async fn hydrate_messages_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    rows: &[&PgRow],
) -> Result<Vec<Message>, DomainError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let mut msg_ids: Vec<String> = Vec::with_capacity(rows.len());
    let mut seen_msg_ids: HashSet<String> = HashSet::with_capacity(rows.len());
    let mut has_duplicate_msg_ids = false;
    let mut sender_channel_ids: Vec<String> = Vec::new();
    let mut sender_member_ids: Vec<String> = Vec::new();
    let mut seen_sender_pairs: HashSet<(String, String)> = HashSet::new();
    let mut cross_channel_ids: Vec<String> = Vec::new();
    let mut seen_cross_channel_ids: HashSet<String> = HashSet::new();

    for row in rows {
        let msg_id: String = row.get("id");
        if seen_msg_ids.insert(msg_id.clone()) {
            msg_ids.push(msg_id);
        } else {
            has_duplicate_msg_ids = true;
        }
        let sender_channel_id: String = row.get("sender_channel_id");
        let sender_id: String = row.get("publisher_id");
        if seen_sender_pairs.insert((sender_channel_id.clone(), sender_id.clone())) {
            sender_channel_ids.push(sender_channel_id.clone());
            sender_member_ids.push(sender_id);
        }
        if sender_channel_id != channel_id
            && seen_cross_channel_ids.insert(sender_channel_id.clone())
        {
            cross_channel_ids.push(sender_channel_id);
        }
    }

    // 1. Batch-load sender display names by (room_id, sender_channel_id, publisher_id)
    // including soft-deleted members so historical messages keep their sender names.
    let member_rows = sqlx::query(
        "SELECT channel_id, id, name
         FROM members
         WHERE room_id = $1
           AND (channel_id, id) IN (
               SELECT u.channel_id, u.id
               FROM unnest($2::text[], $3::text[]) AS u(channel_id, id)
           )",
    )
    .bind(room_id)
    .bind(&sender_channel_ids)
    .bind(&sender_member_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let mut sender_names: HashMap<(String, String), String> =
        HashMap::with_capacity(member_rows.len());
    for r in member_rows {
        sender_names.insert((r.get("channel_id"), r.get("id")), r.get("name"));
    }

    // 1b. Batch-load source channel names only when cross-channel messages are present
    // (including archived and soft-deleted channels).
    let mut channel_names: HashMap<String, String> =
        HashMap::with_capacity(cross_channel_ids.len());
    if !cross_channel_ids.is_empty() {
        let ch_rows =
            sqlx::query("SELECT id, name FROM channels WHERE room_id = $1 AND id = ANY($2)")
                .bind(room_id)
                .bind(&cross_channel_ids)
                .fetch_all(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
        for r in ch_rows {
            channel_names.insert(r.get("id"), r.get("name"));
        }
    }

    // 2. Batch-load member mentions ordered by position ASC
    let mention_rows = sqlx::query(
        "SELECT message_id, member_id FROM message_mentions
         WHERE room_id = $1 AND channel_id = $2 AND message_id = ANY($3)
         ORDER BY position ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(&msg_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let mut mentions_map: HashMap<String, Vec<String>> = HashMap::with_capacity(msg_ids.len());
    for r in mention_rows {
        let mid: String = r.get("message_id");
        let member_id: String = r.get("member_id");
        mentions_map.entry(mid).or_default().push(member_id);
    }

    // 3. Batch-load group mentions ordered by position ASC
    let gm_rows = sqlx::query(
        "SELECT message_id, group_id, group_name FROM message_group_mentions
         WHERE room_id = $1 AND channel_id = $2 AND message_id = ANY($3)
         ORDER BY position ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(&msg_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let mut group_ids_map: HashMap<String, Vec<String>> = HashMap::with_capacity(msg_ids.len());
    let mut group_mentions_map: HashMap<String, Vec<MessageGroupMention>> =
        HashMap::with_capacity(msg_ids.len());
    for r in gm_rows {
        let mid: String = r.get("message_id");
        let gid: String = r.get("group_id");
        let gname: String = r.get("group_name");
        group_ids_map
            .entry(mid.clone())
            .or_default()
            .push(gid.clone());
        group_mentions_map
            .entry(mid)
            .or_default()
            .push(MessageGroupMention {
                group_id: gid,
                name: gname,
            });
    }

    // 4. Batch-load recipients ordered by position ASC
    let recipient_rows = sqlx::query(
        "SELECT message_id, member_id FROM message_recipients
         WHERE room_id = $1 AND channel_id = $2 AND message_id = ANY($3)
         ORDER BY position ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(&msg_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let mut recipients_map: HashMap<String, Vec<String>> = HashMap::with_capacity(msg_ids.len());
    for r in recipient_rows {
        let mid: String = r.get("message_id");
        let member_id: String = r.get("member_id");
        recipients_map.entry(mid).or_default().push(member_id);
    }

    // 5. Batch-load deliveries ordered by insertion_order ASC
    let delivery_rows = sqlx::query(
        "SELECT message_id, id, target_member_id, target_session_id, client_message_id, status, delivery_mode, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, deleted_at
         FROM deliveries
         WHERE room_id = $1 AND channel_id = $2 AND message_id = ANY($3)
         ORDER BY insertion_order ASC",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(&msg_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let mut deliveries_map: HashMap<String, Vec<Delivery>> = HashMap::with_capacity(msg_ids.len());
    for r in &delivery_rows {
        let mid: String = r.get("message_id");
        deliveries_map
            .entry(mid)
            .or_default()
            .push(delivery_from_pg(r));
    }

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let msg_id: String = row.get("id");
        let raw_sender_channel_id: String = row.get("sender_channel_id");
        let sender_id: String = row.get("publisher_id");
        let sender_name = sender_names
            .get(&(raw_sender_channel_id.clone(), sender_id.clone()))
            .cloned()
            .unwrap_or_default();
        let (sender_channel_id, sender_channel_name) = if raw_sender_channel_id != channel_id {
            let name = channel_names.get(&raw_sender_channel_id).cloned();
            (Some(raw_sender_channel_id), name)
        } else {
            (None, None)
        };
        let (mentioned_member_ids, mentioned_group_ids, group_mentions, recipient_ids, deliveries) =
            if has_duplicate_msg_ids {
                (
                    mentions_map.get(&msg_id).cloned().unwrap_or_default(),
                    group_ids_map.get(&msg_id).cloned().unwrap_or_default(),
                    group_mentions_map.get(&msg_id).cloned().unwrap_or_default(),
                    recipients_map.get(&msg_id).cloned().unwrap_or_default(),
                    deliveries_map.get(&msg_id).cloned().unwrap_or_default(),
                )
            } else {
                (
                    mentions_map.remove(&msg_id).unwrap_or_default(),
                    group_ids_map.remove(&msg_id).unwrap_or_default(),
                    group_mentions_map.remove(&msg_id).unwrap_or_default(),
                    recipients_map.remove(&msg_id).unwrap_or_default(),
                    deliveries_map.remove(&msg_id).unwrap_or_default(),
                )
            };
        let caps_raw: String = row.get("capabilities");
        let kind_raw: String = row.get("message_kind");
        let meta_raw: Option<String> = row.get("meta_json");
        out.push(Message {
            id: msg_id,
            publication_id: row.get("publication_id"),
            seq: row.get("seq"),
            sender_id,
            sender_name,
            sender_channel_id,
            sender_channel_name,
            content: row.get("content"),
            capabilities: parse_capabilities(&caps_raw),
            mentioned_member_ids,
            mentioned_group_ids,
            group_mentions,
            recipient_ids,
            reply_to_message_id: row.get("reply_to_message_id"),
            created_at: row.get("created_at"),
            deliveries,
            message_kind: parse_message_kind(&kind_raw),
            direct_meta: parse_direct_meta(meta_raw.as_deref()),
        });
    }
    Ok(out)
}

pub(super) async fn hydrate_message_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    row: &PgRow,
) -> Result<Message, DomainError> {
    let mut hydrated = hydrate_messages_pg_conn(conn, room_id, channel_id, &[row]).await?;
    Ok(hydrated.remove(0))
}

pub(in crate::repo) async fn require_active_channel_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
) -> Result<(), DomainError> {
    let row = sqlx::query(
        "SELECT c.status, c.is_deleted, r.is_deleted AS room_deleted
         FROM channels c
         LEFT JOIN rooms r ON r.id = c.room_id
         WHERE c.room_id = ? AND c.id = ?",
    )
    .bind(room_id)
    .bind(channel_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let Some(row) = row else {
        return Err(DomainError::not_found("channel_not_found", "频道不存在"));
    };
    let room_deleted: Option<i64> = row.get("room_deleted");
    if room_deleted != Some(0) {
        return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
    }
    let ch_deleted: i64 = row.get("is_deleted");
    if ch_deleted != 0 {
        return Err(DomainError::conflict("channel_unavailable", "频道已删除"));
    }
    let status: String = row.get("status");
    if status == "archived" {
        return Err(DomainError::conflict(
            "channel_archived",
            "频道已归档，当前为只读",
        ));
    }
    Ok(())
}

pub(in crate::repo) async fn require_active_channel_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
) -> Result<(), DomainError> {
    let row = sqlx::query(
        "SELECT c.status, c.is_deleted, r.is_deleted AS room_deleted
         FROM channels c
         LEFT JOIN rooms r ON r.id = c.room_id
         WHERE c.room_id = $1 AND c.id = $2",
    )
    .bind(room_id)
    .bind(channel_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let Some(row) = row else {
        return Err(DomainError::not_found("channel_not_found", "频道不存在"));
    };
    let room_deleted: Option<bool> = row.get("room_deleted");
    if room_deleted != Some(false) {
        return Err(DomainError::not_found("room_not_found", "聊天室不存在"));
    }
    let ch_deleted: bool = row.get("is_deleted");
    if ch_deleted {
        return Err(DomainError::conflict("channel_unavailable", "频道已删除"));
    }
    let status: String = row.get("status");
    if status == "archived" {
        return Err(DomainError::conflict(
            "channel_archived",
            "频道已归档，当前为只读",
        ));
    }
    Ok(())
}
