use std::collections::HashSet;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{HostingMode, Member, MemberKind, Presence};
use sqlx::Row;

use super::helpers::{collect_ordered_room_and_channel_locks, member_from_pg, member_from_sqlite};
use crate::pool::DbPool;
use crate::repo::locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_channels_pg, lock_room_pg,
};
use crate::repo::{format_ts, map_sqlx_error, Storage};

impl Storage {
    /// Mark a closed session and all of its active bound members `offline` using the current UTC
    /// timestamp (aligned with desktop-exit persistence).
    pub async fn mark_session_and_members_offline_now(
        &self,
        session_id: &str,
        activity: &str,
        activity_source: &str,
    ) -> Result<(), DomainError> {
        let now = Utc::now();
        let bindings = self.list_active_session_bindings(session_id).await?;
        if let Some(first) = bindings.first() {
            self.update_member_and_session_presence_atomic(
                &first.room_id,
                &first.channel_id,
                &first.member_id,
                session_id,
                Presence::Offline,
                activity,
                activity_source,
                None,
                None,
                None,
                now,
            )
            .await?;
        }
        self.mark_session_offline_globally(session_id, now).await
    }

    /// Atomically update a session's presence (plus optional name/model/reasoning_effort) and all
    /// active members bound to that session, append `'room'` events, and return the refreshed member.
    #[allow(clippy::too_many_arguments)]
    pub async fn update_member_and_session_presence_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        session_id: &str,
        presence: Presence,
        activity: &str,
        activity_source: &str,
        session_name: Option<&str>,
        session_model: Option<&str>,
        session_reasoning_effort: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Member, DomainError> {
        self.update_member_and_session_presence_inner(
            room_id,
            channel_id,
            member_id,
            session_id,
            presence,
            activity,
            activity_source,
            session_name,
            session_model,
            session_reasoning_effort,
            now,
            false,
        )
        .await
    }

    /// Same as [`Self::update_member_and_session_presence_atomic`], but verifies inside the write
    /// transaction that `(room_id, channel_id, member_id)` is still active and bound to
    /// `session_id`; otherwise rolls back with `409 session_binding_changed` (matching Python
    /// `resume_member` `phase="binding_check"`).
    #[allow(clippy::too_many_arguments)]
    pub async fn update_member_and_session_presence_for_resume_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        session_id: &str,
        presence: Presence,
        activity: &str,
        activity_source: &str,
        session_name: Option<&str>,
        session_model: Option<&str>,
        session_reasoning_effort: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Member, DomainError> {
        self.update_member_and_session_presence_inner(
            room_id,
            channel_id,
            member_id,
            session_id,
            presence,
            activity,
            activity_source,
            session_name,
            session_model,
            session_reasoning_effort,
            now,
            true,
        )
        .await
    }

    /// Update `sessions.model` and/or `sessions.reasoning_effort` for `(room_id, session_id)`
    /// (`None` preserves the existing value; `Some(None)` explicitly clears `reasoning_effort` to
    /// `NULL`) and append `kind='session'` events to all active channels in `room_id` bound to
    /// that session (without overwriting concurrent `name`/`presence` updates).
    pub async fn update_session_model_atomic(
        &self,
        room_id: &str,
        session_id: &str,
        model: Option<&str>,
        reasoning_effort: Option<Option<&str>>,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(now);
                let current = sqlx::query(
                    "SELECT model, reasoning_effort FROM sessions WHERE room_id = ? AND LOWER(id) = LOWER(?)",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let Some(row) = current else {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                };
                let existing_model: Option<String> = row.get("model");
                let existing_effort: Option<String> = row.get("reasoning_effort");
                let next_model = model.or(existing_model.as_deref());
                let next_effort = match reasoning_effort {
                    Some(v) => v,
                    None => existing_effort.as_deref(),
                };
                if existing_model.as_deref() == next_model
                    && existing_effort.as_deref() == next_effort
                {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                }
                sqlx::query(
                    "UPDATE sessions SET model = ?, reasoning_effort = ?, updated_at = ?
                     WHERE room_id = ? AND LOWER(id) = LOWER(?)",
                )
                .bind(next_model)
                .bind(next_effort)
                .bind(&ts)
                .bind(room_id)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let channels: Vec<String> = sqlx::query_scalar(
                    "SELECT DISTINCT m.channel_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND c.is_deleted = 0 AND c.status = 'active'
                     WHERE m.room_id = ? AND m.is_deleted = 0
                       AND m.session_id IS NOT NULL AND LOWER(m.session_id) = LOWER(?)
                     ORDER BY m.channel_id ASC",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for cid in &channels {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'session', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(cid)
                    .bind(session_id)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(channels.iter().map(String::as_str));
                Ok(true)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                let current = sqlx::query(
                    "SELECT model, reasoning_effort FROM sessions WHERE room_id = $1 AND LOWER(id) = LOWER($2)",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let Some(row) = current else {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                };
                let existing_model: Option<String> = row.get("model");
                let existing_effort: Option<String> = row.get("reasoning_effort");
                let next_model = model.or(existing_model.as_deref());
                let next_effort = match reasoning_effort {
                    Some(v) => v,
                    None => existing_effort.as_deref(),
                };
                if existing_model.as_deref() == next_model
                    && existing_effort.as_deref() == next_effort
                {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(false);
                }
                let channels: Vec<String> = sqlx::query_scalar(
                    "SELECT DISTINCT m.channel_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     WHERE m.room_id = $1 AND NOT m.is_deleted
                       AND m.session_id IS NOT NULL AND LOWER(m.session_id) = LOWER($2)
                     ORDER BY m.channel_id ASC",
                )
                .bind(room_id)
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let lock_pairs: Vec<(String, String)> = channels
                    .iter()
                    .map(|cid| (room_id.to_string(), cid.clone()))
                    .collect();
                lock_channels_pg(&mut tx, &lock_pairs).await?;
                sqlx::query(
                    "UPDATE sessions SET model = $1, reasoning_effort = $2, updated_at = $3
                     WHERE room_id = $4 AND LOWER(id) = LOWER($5)",
                )
                .bind(next_model)
                .bind(next_effort)
                .bind(now)
                .bind(room_id)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for cid in &channels {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'session', $3, NULL, $4)",
                    )
                    .bind(room_id)
                    .bind(cid)
                    .bind(session_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(channels.iter().map(String::as_str));
                Ok(true)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn update_member_and_session_presence_inner(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        session_id: &str,
        presence: Presence,
        activity: &str,
        activity_source: &str,
        session_name: Option<&str>,
        session_model: Option<&str>,
        session_reasoning_effort: Option<&str>,
        now: DateTime<Utc>,
        verify_target_binding: bool,
    ) -> Result<Member, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(now);

                if verify_target_binding {
                    let current_sid: Option<Option<String>> = sqlx::query_scalar(
                        "SELECT session_id FROM members
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    let bound_matches = current_sid
                        .flatten()
                        .is_some_and(|sid| sid.eq_ignore_ascii_case(session_id));
                    if !bound_matches {
                        return Err(DomainError::conflict(
                            "session_binding_changed",
                            "成员会话绑定已变更",
                        ));
                    }
                }

                sqlx::query(
                    "UPDATE sessions
                     SET presence = ?,
                         observed_at = ?,
                         updated_at = ?,
                         name = COALESCE(?, name),
                         model = COALESCE(?, model),
                         reasoning_effort = COALESCE(?, reasoning_effort)
                     WHERE LOWER(id) = LOWER(?)",
                )
                .bind(presence.as_str())
                .bind(&ts)
                .bind(&ts)
                .bind(session_name)
                .bind(session_model)
                .bind(session_reasoning_effort)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let bound_rows = sqlx::query(
                    "SELECT m.room_id, m.channel_id, m.id AS member_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND c.is_deleted = 0 AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND r.is_deleted = 0
                     WHERE m.is_deleted = 0
                       AND m.hosting_mode = 'managed'
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER(?)",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut event_channels: HashSet<(String, String)> = HashSet::new();
                event_channels.insert((room_id.to_string(), channel_id.to_string()));
                for r in &bound_rows {
                    let b_room: String = r.get("room_id");
                    let b_ch: String = r.get("channel_id");
                    let b_mid: String = r.get("member_id");
                    sqlx::query(
                        "UPDATE members
                         SET presence = ?, activity = ?, activity_source = ?, observed_at = ?, updated_at = ?
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(presence.as_str())
                    .bind(activity)
                    .bind(activity_source)
                    .bind(&ts)
                    .bind(&ts)
                    .bind(&b_room)
                    .bind(&b_ch)
                    .bind(&b_mid)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    event_channels.insert((b_room, b_ch));
                }

                // Ensure the target member itself is updated even if session_id casing/state differed.
                sqlx::query(
                    "UPDATE members
                     SET presence = ?, activity = ?, activity_source = ?, observed_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(presence.as_str())
                .bind(activity)
                .bind(activity_source)
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut sorted_channels: Vec<(String, String)> =
                    event_channels.into_iter().collect();
                sorted_channels.sort();
                for (r_id, c_id) in &sorted_channels {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'room', ?, NULL, ?)",
                    )
                    .bind(r_id)
                    .bind(c_id)
                    .bind(r_id)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let refreshed = member_from_sqlite(&row);

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(sorted_channels.iter().map(|(_, c)| c.as_str()));
                Ok(refreshed)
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
                    "SELECT m.room_id, m.channel_id, m.id AS member_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     WHERE NOT m.is_deleted
                       AND m.hosting_mode = 'managed'
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER($1)
                     ORDER BY m.room_id ASC, m.channel_id ASC, m.id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut channel_targets: Vec<(String, String)> =
                    vec![(room_id.to_string(), channel_id.to_string())];
                for r in &pre_bound_rows {
                    channel_targets.push((r.get("room_id"), r.get("channel_id")));
                }
                let mut extra_rooms = session_rooms;
                extra_rooms.push(room_id.to_string());
                let (ordered_rooms, ordered_channels) =
                    collect_ordered_room_and_channel_locks(extra_rooms, channel_targets);
                for r_id in &ordered_rooms {
                    lock_room_pg(&mut tx, r_id).await?;
                }
                lock_channels_pg(&mut tx, &ordered_channels).await?;

                if verify_target_binding {
                    let current_sid: Option<Option<String>> = sqlx::query_scalar(
                        "SELECT session_id FROM members
                         WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    let bound_matches = current_sid
                        .flatten()
                        .is_some_and(|sid| sid.eq_ignore_ascii_case(session_id));
                    if !bound_matches {
                        return Err(DomainError::conflict(
                            "session_binding_changed",
                            "成员会话绑定已变更",
                        ));
                    }
                }

                sqlx::query(
                    "UPDATE sessions
                     SET presence = $1,
                         observed_at = $2,
                         updated_at = $2,
                         name = COALESCE($3, name),
                         model = COALESCE($4, model),
                         reasoning_effort = COALESCE($5, reasoning_effort)
                     WHERE LOWER(id) = LOWER($6)",
                )
                .bind(presence.as_str())
                .bind(now)
                .bind(session_name)
                .bind(session_model)
                .bind(session_reasoning_effort)
                .bind(session_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let bound_rows = sqlx::query(
                    "SELECT m.room_id, m.channel_id, m.id AS member_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     WHERE NOT m.is_deleted
                       AND m.hosting_mode = 'managed'
                       AND m.session_id IS NOT NULL
                       AND LOWER(m.session_id) = LOWER($1)
                     ORDER BY m.room_id ASC, m.channel_id ASC, m.id ASC",
                )
                .bind(session_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut event_channels: HashSet<(String, String)> = HashSet::new();
                event_channels.insert((room_id.to_string(), channel_id.to_string()));
                for r in &bound_rows {
                    let b_room: String = r.get("room_id");
                    let b_ch: String = r.get("channel_id");
                    let b_mid: String = r.get("member_id");
                    sqlx::query(
                        "UPDATE members
                         SET presence = $1, activity = $2, activity_source = $3, observed_at = $4, updated_at = $4
                         WHERE room_id = $5 AND channel_id = $6 AND id = $7 AND NOT is_deleted",
                    )
                    .bind(presence.as_str())
                    .bind(activity)
                    .bind(activity_source)
                    .bind(now)
                    .bind(&b_room)
                    .bind(&b_ch)
                    .bind(&b_mid)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    event_channels.insert((b_room, b_ch));
                }

                sqlx::query(
                    "UPDATE members
                     SET presence = $1, activity = $2, activity_source = $3, observed_at = $4, updated_at = $4
                     WHERE room_id = $5 AND channel_id = $6 AND id = $7 AND NOT is_deleted",
                )
                .bind(presence.as_str())
                .bind(activity)
                .bind(activity_source)
                .bind(now)
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut sorted_channels: Vec<(String, String)> =
                    event_channels.into_iter().collect();
                sorted_channels.sort();
                for (r_id, c_id) in &sorted_channels {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'room', $3, NULL, $4)",
                    )
                    .bind(r_id)
                    .bind(c_id)
                    .bind(r_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let refreshed = member_from_pg(&row);

                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(sorted_channels.iter().map(|(_, c)| c.as_str()));
                Ok(refreshed)
            }
        }
    }

    /// Atomically update an active agent member's `hosting_mode` (and optional `activity` text)
    /// and append a `'member'` room event when modified.
    pub async fn update_member_hosting_mode_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        hosting_mode: HostingMode,
        activity: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Member, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let mut member = member_from_sqlite(&row);
                if member.kind == MemberKind::Human {
                    return Err(DomainError::invalid_input(
                        "human_member_edit_forbidden",
                        "不能编辑固定用户成员",
                    ));
                }

                let next_activity = activity.unwrap_or(&member.activity).to_string();
                let changed =
                    member.hosting_mode != hosting_mode || member.activity != next_activity;
                member.hosting_mode = hosting_mode;
                member.activity = next_activity;
                member.validate()?;

                if changed {
                    let ts = format_ts(now);
                    sqlx::query(
                        "UPDATE members
                         SET hosting_mode = ?, activity = ?, updated_at = ?
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(member.hosting_mode.as_str())
                    .bind(&member.activity)
                    .bind(&ts)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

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
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                if changed {
                    self.notify_channel_event(channel_id);
                }
                Ok(member)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let row = sqlx::query(
                    "SELECT id, kind, session_id, group_id, name, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                     FROM members
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .ok_or_else(|| DomainError::not_found("member_not_found", "成员不存在"))?;
                let mut member = member_from_pg(&row);
                if member.kind == MemberKind::Human {
                    return Err(DomainError::invalid_input(
                        "human_member_edit_forbidden",
                        "不能编辑固定用户成员",
                    ));
                }

                let next_activity = activity.unwrap_or(&member.activity).to_string();
                let changed =
                    member.hosting_mode != hosting_mode || member.activity != next_activity;
                member.hosting_mode = hosting_mode;
                member.activity = next_activity;
                member.validate()?;

                if changed {
                    sqlx::query(
                        "UPDATE members
                         SET hosting_mode = $1, activity = $2, updated_at = $3
                         WHERE room_id = $4 AND channel_id = $5 AND id = $6 AND NOT is_deleted",
                    )
                    .bind(member.hosting_mode.as_str())
                    .bind(&member.activity)
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES ($1, $2, 'member', $3, NULL, $4)",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                if changed {
                    self.notify_channel_event(channel_id);
                }
                Ok(member)
            }
        }
    }

    /// Lightweight update recording when an external (non-managed) session last interacted with
    /// Conflua APIs for a given channel member.
    pub async fn touch_member_external_seen(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        seen_at: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(seen_at);
                let affected = sqlx::query(
                    "UPDATE members
                     SET last_external_seen_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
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
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let affected = sqlx::query(
                    "UPDATE members
                     SET last_external_seen_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(seen_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(member_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                tx.commit().await.map_err(map_sqlx_error)?;
                affected
            }
        };
        Ok(affected > 0)
    }

    /// Append `'session'` room events to every OTHER active channel in `room_id` that has an
    /// active agent member bound to any session in `session_ids` (mirroring Python
    /// `record_session_changes` so sibling channels refresh `joinedChannels`).
    pub async fn record_session_changes_for_other_channels(
        &self,
        room_id: &str,
        session_ids: &[String],
        exclude_channel_ids: &[&str],
        now: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        let target_lowers: HashSet<String> = session_ids
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if target_lowers.is_empty() {
            return Ok(());
        }
        let excluded: HashSet<&str> = exclude_channel_ids.iter().copied().collect();

        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(now);
                let rows = sqlx::query(
                    "SELECT DISTINCT m.channel_id, m.session_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND c.is_deleted = 0 AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND r.is_deleted = 0
                     WHERE m.room_id = ?
                       AND m.kind = 'agent'
                       AND m.is_deleted = 0
                       AND m.session_id IS NOT NULL
                     ORDER BY m.channel_id ASC, m.session_id ASC",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut affected: Vec<(String, String)> = rows
                    .into_iter()
                    .filter_map(|row| {
                        let cid: String = row.get("channel_id");
                        let sid: String = row.get("session_id");
                        if !excluded.contains(cid.as_str())
                            && target_lowers.contains(&sid.to_ascii_lowercase())
                        {
                            Some((cid, sid))
                        } else {
                            None
                        }
                    })
                    .collect();
                affected.sort();
                affected.dedup();

                for (cid, sid) in &affected {
                    sqlx::query(
                        "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                         VALUES (?, ?, 'session', ?, NULL, ?)",
                    )
                    .bind(room_id)
                    .bind(cid)
                    .bind(sid)
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(affected.iter().map(|(cid, _)| cid.as_str()));
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_room_pg(&mut tx, room_id).await?;
                let rows = sqlx::query(
                    "SELECT DISTINCT m.channel_id, m.session_id
                     FROM members m
                     INNER JOIN channels c
                       ON c.room_id = m.room_id AND c.id = m.channel_id
                      AND NOT c.is_deleted AND c.status = 'active'
                     INNER JOIN rooms r
                       ON r.id = m.room_id AND NOT r.is_deleted
                     WHERE m.room_id = $1
                       AND m.kind = 'agent'
                       AND NOT m.is_deleted
                       AND m.session_id IS NOT NULL
                     ORDER BY m.channel_id ASC, m.session_id ASC",
                )
                .bind(room_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut affected: Vec<(String, String)> = rows
                    .into_iter()
                    .filter_map(|row| {
                        let cid: String = row.get("channel_id");
                        let sid: String = row.get("session_id");
                        if !excluded.contains(cid.as_str())
                            && target_lowers.contains(&sid.to_ascii_lowercase())
                        {
                            Some((cid, sid))
                        } else {
                            None
                        }
                    })
                    .collect();
                affected.sort();
                affected.dedup();

                if !affected.is_empty() {
                    let lock_pairs: Vec<(String, String)> = affected
                        .iter()
                        .map(|(cid, _)| (room_id.to_string(), cid.clone()))
                        .collect();
                    lock_channels_pg(&mut tx, &lock_pairs).await?;
                    for (cid, sid) in &affected {
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'session', $3, NULL, $4)",
                        )
                        .bind(room_id)
                        .bind(cid)
                        .bind(sid)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                    }
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(affected.iter().map(|(cid, _)| cid.as_str()));
            }
        }
        Ok(())
    }
}
