use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use serde_json::Value;
use sqlx::Row;

use super::filter::sqlite_placeholders;
use super::helpers::{append_room_event_pg_conn, append_room_event_sqlite_conn};
use super::{QueuedActivationCandidate, QUEUED_NOTE};
use crate::pool::DbPool;
use crate::repo::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_channels_pg};
use crate::repo::{format_ts, map_sqlx_error, PoolRef, Storage};

impl Storage {
    /// List active unconfirmed (`queued` / `unknown`) Codex client message IDs grouped by
    /// `target_session_id` across active non-deleted rooms and channels.
    pub async fn list_unconfirmed_codex_inputs(
        &self,
    ) -> Result<HashMap<String, Vec<String>>, DomainError> {
        let mut grouped: HashMap<String, Vec<String>> = HashMap::new();
        let mut seen: HashMap<String, HashSet<String>> = HashMap::new();
        let pairs: Vec<(String, String)> = match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT d.target_session_id, d.client_message_id
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                     INNER JOIN channels c
                       ON c.room_id = d.room_id AND c.id = d.channel_id
                     INNER JOIN rooms r
                       ON r.id = d.room_id
                     INNER JOIN sessions s
                       ON s.room_id = d.room_id AND s.id = d.target_session_id
                     WHERE d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND c.is_deleted = 0
                       AND c.status = 'active'
                       AND r.is_deleted = 0
                       AND d.delivery_mode = 'push'
                       AND d.status IN ('queued', 'unknown')
                       AND LOWER(TRIM(s.runtime)) IN ('codex', '')
                     ORDER BY d.rowid ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                rows.into_iter()
                    .map(|r| (r.get("target_session_id"), r.get("client_message_id")))
                    .collect()
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT d.target_session_id, d.client_message_id
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                     INNER JOIN channels c
                       ON c.room_id = d.room_id AND c.id = d.channel_id
                     INNER JOIN rooms r
                       ON r.id = d.room_id
                     INNER JOIN sessions s
                       ON s.room_id = d.room_id AND s.id = d.target_session_id
                     WHERE NOT d.is_deleted
                       AND NOT m.is_deleted
                       AND NOT c.is_deleted
                       AND c.status = 'active'
                       AND NOT r.is_deleted
                       AND d.delivery_mode = 'push'
                       AND d.status IN ('queued', 'unknown')
                       AND LOWER(TRIM(s.runtime)) IN ('codex', '')
                     ORDER BY d.insertion_order ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                rows.into_iter()
                    .map(|r| (r.get("target_session_id"), r.get("client_message_id")))
                    .collect()
            }
        };
        for (sid, cid) in pairs {
            if seen.entry(sid.clone()).or_default().insert(cid.clone()) {
                grouped.entry(sid).or_default().push(cid);
            }
        }
        Ok(grouped)
    }

    /// Atomically confirm a `queued` or `unknown` delivery as `received` with Codex history
    /// evidence (`item_id`, `turn_id`), clearing `error`/`note` and appending `'delivery'` events.
    ///
    /// Mirrors Python `SQLAlchemyDeliveryRepository.confirm_input`.
    pub async fn confirm_delivery_received_atomic(
        &self,
        session_id: &str,
        client_message_id: &str,
        item_id: &str,
        turn_id: &str,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        if item_id.trim().is_empty() || turn_id.trim().is_empty() {
            return Err(DomainError::invalid_input(
                "delivery_invalid",
                "Received delivery confirmation requires non-empty item_id and turn_id",
            ));
        }
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let now_str = format_ts(now);
                let changed = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'received',
                         received_at = ?,
                         received_item_id = ?,
                         received_turn_id = ?,
                         error = NULL,
                         note = NULL,
                         updated_at = ?
                     WHERE target_session_id = ?
                       AND client_message_id = ?
                       AND delivery_mode = 'push'
                       AND is_deleted = 0
                       AND status IN ('queued', 'unknown')
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(&now_str)
                .bind(item_id)
                .bind(turn_id)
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
                       AND delivery_mode = 'push'
                       AND NOT is_deleted
                       AND status IN ('queued', 'unknown')",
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
                     SET status = 'received',
                         received_at = $1,
                         received_item_id = $2,
                         received_turn_id = $3,
                         error = NULL,
                         note = NULL,
                         updated_at = $1
                     WHERE target_session_id = $4
                       AND client_message_id = $5
                       AND delivery_mode = 'push'
                       AND NOT is_deleted
                       AND status IN ('queued', 'unknown')
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(now)
                .bind(item_id)
                .bind(turn_id)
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

    /// Atomically recover an `unknown` delivery to `queued` once confirmed in Codex's external
    /// queue, storing stripped receipt metadata and appending `'delivery'` room events.
    ///
    /// Mirrors Python `SQLAlchemyDeliveryRepository.confirm_queue`.
    pub async fn confirm_delivery_queued_atomic(
        &self,
        session_id: &str,
        client_message_id: &str,
        queued_submission_id: &str,
        receipt: &Value,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        if queued_submission_id.trim().is_empty() {
            return Err(DomainError::invalid_input(
                "delivery_invalid",
                "Queue evidence requires a non-empty queued_submission_id",
            ));
        }
        let receipt_json = if let Some(obj) = receipt.as_object() {
            if let Some(id_val) = obj.get("id") {
                if id_val.as_str() != Some(queued_submission_id) {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Queue evidence does not match the original request",
                    ));
                }
            }
            if let Some(cid_val) = obj.get("clientUserMessageId") {
                if cid_val.as_str() != Some(client_message_id) {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Queue evidence does not match the original request",
                    ));
                }
            }
            let stripped: serde_json::Map<String, Value> = obj
                .iter()
                .filter(|(k, _)| !matches!(k.as_str(), "id" | "clientUserMessageId" | "input"))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            Value::Object(stripped).to_string()
        } else {
            "{}".to_string()
        };

        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let now_str = format_ts(now);
                let changed = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'queued',
                         submission_method = 'queue',
                         queued_submission_id = ?,
                         queued_at = ?,
                         receipt_metadata = ?,
                         note = ?,
                         error = NULL,
                         next_attempt_at = ?,
                         updated_at = ?
                     WHERE target_session_id = ?
                       AND client_message_id = ?
                       AND status = 'unknown'
                       AND delivery_mode = 'push'
                       AND is_deleted = 0
                       AND submission_method IS NOT 'steer'
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(queued_submission_id)
                .bind(&now_str)
                .bind(&receipt_json)
                .bind(QUEUED_NOTE)
                .bind(&now_str)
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
                       AND status = 'unknown'
                       AND delivery_mode = 'push'
                       AND NOT is_deleted
                       AND submission_method IS DISTINCT FROM 'steer'",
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
                     SET status = 'queued',
                         submission_method = 'queue',
                         queued_submission_id = $1,
                         queued_at = $2,
                         receipt_metadata = $3,
                         note = $4,
                         error = NULL,
                         next_attempt_at = $2,
                         updated_at = $2
                     WHERE target_session_id = $5
                       AND client_message_id = $6
                       AND status = 'unknown'
                       AND delivery_mode = 'push'
                       AND NOT is_deleted
                       AND submission_method IS DISTINCT FROM 'steer'
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(queued_submission_id)
                .bind(now)
                .bind(&receipt_json)
                .bind(QUEUED_NOTE)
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

    /// List queued Codex deliveries eligible for one-time queue head activation across active
    /// rooms, active channels, and active bound agent members, excluding `excluded_sessions` and
    /// any session with an in-flight `submitting` delivery.
    pub async fn list_queued_activation_candidates(
        &self,
        excluded_sessions: &HashSet<String>,
        now: DateTime<Utc>,
    ) -> Result<Vec<QueuedActivationCandidate>, DomainError> {
        let excluded: Vec<String> = excluded_sessions.iter().cloned().collect();
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let now_str = format_ts(now);
                let mut sql = String::from(
                    "SELECT d.room_id, d.channel_id, d.id AS delivery_id, d.target_session_id,
                            d.queued_submission_id, d.client_message_id
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                     INNER JOIN channels c
                       ON c.room_id = d.room_id AND c.id = d.channel_id
                     INNER JOIN rooms r
                       ON r.id = d.room_id
                     INNER JOIN members mb
                       ON mb.room_id = d.room_id
                      AND mb.channel_id = d.channel_id
                      AND mb.id = d.target_member_id
                     WHERE d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND c.is_deleted = 0
                       AND c.status = 'active'
                       AND r.is_deleted = 0
                       AND mb.is_deleted = 0
                       AND mb.kind = 'agent'
                       AND mb.hosting_mode = 'managed'
                       AND mb.session_id = d.target_session_id
                       AND d.delivery_mode = 'push'
                       AND d.status = 'queued'
                       AND d.submission_method = 'queue'
                       AND d.queued_submission_id IS NOT NULL
                       AND length(trim(d.queued_submission_id)) > 0
                       AND d.activation_attempted_at IS NULL
                       AND (d.next_attempt_at IS NULL OR julianday(d.next_attempt_at) <= julianday(?))
                       AND NOT EXISTS (
                           SELECT 1 FROM deliveries busy
                           WHERE busy.target_session_id = d.target_session_id
                             AND busy.status = 'submitting'
                             AND busy.is_deleted = 0
                       )",
                );
                if !excluded.is_empty() {
                    sql.push_str(&format!(
                        " AND d.target_session_id NOT IN ({})",
                        sqlite_placeholders(excluded.len())
                    ));
                }
                sql.push_str(
                    " ORDER BY COALESCE(julianday(d.next_attempt_at), 0) ASC, d.rowid ASC",
                );
                let mut q = sqlx::query(&sql).bind(&now_str);
                for sid in &excluded {
                    q = q.bind(sid);
                }
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| QueuedActivationCandidate {
                        room_id: r.get("room_id"),
                        channel_id: r.get("channel_id"),
                        delivery_id: r.get("delivery_id"),
                        target_session_id: r.get("target_session_id"),
                        queued_submission_id: r.get("queued_submission_id"),
                        client_message_id: r.get("client_message_id"),
                    })
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = if excluded.is_empty() {
                    sqlx::query(
                        "SELECT d.room_id, d.channel_id, d.id AS delivery_id, d.target_session_id,
                                d.queued_submission_id, d.client_message_id
                         FROM deliveries d
                         INNER JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         INNER JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         INNER JOIN rooms r
                           ON r.id = d.room_id
                         INNER JOIN members mb
                           ON mb.room_id = d.room_id
                          AND mb.channel_id = d.channel_id
                          AND mb.id = d.target_member_id
                         WHERE NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND NOT mb.is_deleted
                           AND mb.kind = 'agent'
                           AND mb.hosting_mode = 'managed'
                           AND mb.session_id = d.target_session_id
                           AND d.delivery_mode = 'push'
                           AND d.status = 'queued'
                           AND d.submission_method = 'queue'
                           AND d.queued_submission_id IS NOT NULL
                           AND length(trim(d.queued_submission_id)) > 0
                           AND d.activation_attempted_at IS NULL
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $1)
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries busy
                               WHERE busy.target_session_id = d.target_session_id
                                 AND busy.status = 'submitting'
                                 AND NOT busy.is_deleted
                           )
                         ORDER BY d.next_attempt_at ASC NULLS FIRST, d.insertion_order ASC",
                    )
                    .bind(now)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "SELECT d.room_id, d.channel_id, d.id AS delivery_id, d.target_session_id,
                                d.queued_submission_id, d.client_message_id
                         FROM deliveries d
                         INNER JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         INNER JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         INNER JOIN rooms r
                           ON r.id = d.room_id
                         INNER JOIN members mb
                           ON mb.room_id = d.room_id
                          AND mb.channel_id = d.channel_id
                          AND mb.id = d.target_member_id
                         WHERE NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND NOT mb.is_deleted
                           AND mb.kind = 'agent'
                           AND mb.hosting_mode = 'managed'
                           AND mb.session_id = d.target_session_id
                           AND d.delivery_mode = 'push'
                           AND d.status = 'queued'
                           AND d.submission_method = 'queue'
                           AND d.queued_submission_id IS NOT NULL
                           AND length(trim(d.queued_submission_id)) > 0
                           AND d.activation_attempted_at IS NULL
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $1)
                           AND NOT (d.target_session_id = ANY($2::text[]))
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries busy
                               WHERE busy.target_session_id = d.target_session_id
                                 AND busy.status = 'submitting'
                                 AND NOT busy.is_deleted
                           )
                         ORDER BY d.next_attempt_at ASC NULLS FIRST, d.insertion_order ASC",
                    )
                    .bind(now)
                    .bind(&excluded)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                };
                Ok(rows
                    .into_iter()
                    .map(|r| QueuedActivationCandidate {
                        room_id: r.get("room_id"),
                        channel_id: r.get("channel_id"),
                        delivery_id: r.get("delivery_id"),
                        target_session_id: r.get("target_session_id"),
                        queued_submission_id: r.get("queued_submission_id"),
                        client_message_id: r.get("client_message_id"),
                    })
                    .collect())
            }
        }
    }

    /// Atomically claim one-time queue activation (`activation_attempted_at = now`,
    /// `next_attempt_at = NULL`, `updated_at = now`) for an active channel/member delivery and
    /// append a `'delivery'` room event.
    ///
    /// Mirrors Python `SQLAlchemyDeliveryRepository.claim_activation`.
    pub async fn claim_activation_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        session_id: &str,
        queued_submission_id: &str,
        client_message_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let active: Option<i64> = sqlx::query_scalar(
                    "SELECT 1
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id
                     WHERE c.room_id = ? AND c.id = ?
                       AND c.is_deleted = 0 AND c.status = 'active'
                       AND r.is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if active.is_none() {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                }
                let now_str = format_ts(now);
                let changed = if let Some(cid) = client_message_id {
                    sqlx::query(
                        "UPDATE deliveries
                         SET activation_attempted_at = ?,
                             next_attempt_at = NULL,
                             updated_at = ?
                         WHERE room_id = ?
                           AND channel_id = ?
                           AND target_session_id = ?
                           AND delivery_mode = 'push'
                           AND status = 'queued'
                           AND submission_method IS NOT 'steer'
                           AND is_deleted = 0
                           AND queued_submission_id = ?
                           AND client_message_id = ?
                           AND activation_attempted_at IS NULL
                           AND EXISTS (
                               SELECT 1 FROM members mb
                               WHERE mb.room_id = deliveries.room_id
                                 AND mb.channel_id = deliveries.channel_id
                                 AND mb.id = deliveries.target_member_id
                                 AND mb.is_deleted = 0
                                 AND mb.kind = 'agent'
                                 AND mb.hosting_mode = 'managed'
                                 AND mb.session_id = deliveries.target_session_id
                           )
                         RETURNING id, message_id",
                    )
                    .bind(&now_str)
                    .bind(&now_str)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(session_id)
                    .bind(queued_submission_id)
                    .bind(cid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "UPDATE deliveries
                         SET activation_attempted_at = ?,
                             next_attempt_at = NULL,
                             updated_at = ?
                         WHERE room_id = ?
                           AND channel_id = ?
                           AND target_session_id = ?
                           AND delivery_mode = 'push'
                           AND status = 'queued'
                           AND submission_method IS NOT 'steer'
                           AND is_deleted = 0
                           AND queued_submission_id = ?
                           AND activation_attempted_at IS NULL
                           AND EXISTS (
                               SELECT 1 FROM members mb
                               WHERE mb.room_id = deliveries.room_id
                                 AND mb.channel_id = deliveries.channel_id
                                 AND mb.id = deliveries.target_member_id
                                 AND mb.is_deleted = 0
                                 AND mb.kind = 'agent'
                                 AND mb.hosting_mode = 'managed'
                                 AND mb.session_id = deliveries.target_session_id
                           )
                         RETURNING id, message_id",
                    )
                    .bind(&now_str)
                    .bind(&now_str)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(session_id)
                    .bind(queued_submission_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                };
                for row in &changed {
                    let did: String = row.get("id");
                    let mid: String = row.get("message_id");
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &did,
                        Some(&mid),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(!changed.is_empty())
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let active: Option<i64> = sqlx::query_scalar(
                    "SELECT 1::BIGINT
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id
                     WHERE c.room_id = $1 AND c.id = $2
                       AND NOT c.is_deleted AND c.status = 'active'
                       AND NOT r.is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if active.is_none() {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                }
                let changed = if let Some(cid) = client_message_id {
                    sqlx::query(
                        "UPDATE deliveries
                         SET activation_attempted_at = $1,
                             next_attempt_at = NULL,
                             updated_at = $1
                         WHERE room_id = $2
                           AND channel_id = $3
                           AND target_session_id = $4
                           AND delivery_mode = 'push'
                           AND status = 'queued'
                           AND submission_method IS DISTINCT FROM 'steer'
                           AND NOT is_deleted
                           AND queued_submission_id = $5
                           AND client_message_id = $6
                           AND activation_attempted_at IS NULL
                           AND EXISTS (
                               SELECT 1 FROM members mb
                               WHERE mb.room_id = deliveries.room_id
                                 AND mb.channel_id = deliveries.channel_id
                                 AND mb.id = deliveries.target_member_id
                                 AND NOT mb.is_deleted
                                 AND mb.kind = 'agent'
                                 AND mb.hosting_mode = 'managed'
                                 AND mb.session_id = deliveries.target_session_id
                           )
                         RETURNING id, message_id",
                    )
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(session_id)
                    .bind(queued_submission_id)
                    .bind(cid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "UPDATE deliveries
                         SET activation_attempted_at = $1,
                             next_attempt_at = NULL,
                             updated_at = $1
                         WHERE room_id = $2
                           AND channel_id = $3
                           AND target_session_id = $4
                           AND delivery_mode = 'push'
                           AND status = 'queued'
                           AND submission_method IS DISTINCT FROM 'steer'
                           AND NOT is_deleted
                           AND queued_submission_id = $5
                           AND activation_attempted_at IS NULL
                           AND EXISTS (
                               SELECT 1 FROM members mb
                               WHERE mb.room_id = deliveries.room_id
                                 AND mb.channel_id = deliveries.channel_id
                                 AND mb.id = deliveries.target_member_id
                                 AND NOT mb.is_deleted
                                 AND mb.kind = 'agent'
                                 AND mb.hosting_mode = 'managed'
                                 AND mb.session_id = deliveries.target_session_id
                           )
                         RETURNING id, message_id",
                    )
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(session_id)
                    .bind(queued_submission_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                };
                for row in &changed {
                    let did: String = row.get("id");
                    let mid: String = row.get("message_id");
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &did,
                        Some(&mid),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(!changed.is_empty())
            }
        }
    }
}
