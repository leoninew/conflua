use std::collections::HashSet;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    DirectChannelState, DirectMessageMeta, HostingMode, Member, MemberKind, Message, MessageKind,
    Presence, Session,
};
use conflua_domain::tsid::new_tsid;
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use super::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg};
use super::messages::helpers::{
    append_room_event_pg_conn, append_room_event_sqlite_conn, insert_message_pg_conn,
    insert_message_sqlite_conn, require_active_channel_pg_conn, require_active_channel_sqlite_conn,
};
use super::messages::PublishOutcome;
use super::{format_ts, map_sqlx_error, parse_ts, PoolRef, Storage};
use crate::pool::DbPool;

fn direct_state_from_sqlite(row: &SqliteRow) -> DirectChannelState {
    let updated_raw: String = row.get("updated_at");
    DirectChannelState {
        room_id: row.get("room_id"),
        channel_id: row.get("channel_id"),
        runtime: row.get("runtime"),
        model: row.get("model"),
        reasoning_effort: row.get("reasoning_effort"),
        member_id: row.get("member_id"),
        session_id: row.get("session_id"),
        updated_at: parse_ts(&updated_raw),
    }
}

fn direct_state_from_pg(row: &PgRow) -> DirectChannelState {
    DirectChannelState {
        room_id: row.get("room_id"),
        channel_id: row.get("channel_id"),
        runtime: row.get("runtime"),
        model: row.get("model"),
        reasoning_effort: row.get("reasoning_effort"),
        member_id: row.get("member_id"),
        session_id: row.get("session_id"),
        updated_at: row.get("updated_at"),
    }
}

/// Request payload for atomically binding/switching the active agent in a direct-chat channel.
#[derive(Debug, Clone)]
pub struct DirectAgentSwitchRequest {
    pub room_id: String,
    pub channel_id: String,
    pub runtime: String,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub member_name: String,
    pub notice_content: Option<String>,
    pub notice_meta: Option<DirectMessageMeta>,
    pub now: DateTime<Utc>,
}

/// Outcome returned by [`Storage::switch_direct_channel_agent_atomic`].
#[derive(Debug, Clone)]
pub struct DirectAgentSwitchOutcome {
    pub state: DirectChannelState,
    pub member: Option<Member>,
    pub notice_message: Option<Message>,
    pub previous_state: Option<DirectChannelState>,
}

fn pick_unique_member_name(base: &str, existing_names: &HashSet<String>) -> String {
    let trimmed = base.trim();
    let candidate_base = if trimmed.is_empty() {
        "Assistant"
    } else {
        trimmed
    };
    if !existing_names.contains(candidate_base) {
        return candidate_base.to_string();
    }
    let mut idx = 2usize;
    loop {
        let candidate = format!("{candidate_base}-{idx}");
        if !existing_names.contains(&candidate) {
            return candidate;
        }
        idx += 1;
    }
}

fn member_initials(name: &str) -> String {
    let chars: Vec<char> = name.chars().take(2).collect();
    if chars.is_empty() {
        "AI".to_string()
    } else {
        chars.into_iter().collect()
    }
}

impl Storage {
    pub async fn get_direct_channel_state(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<Option<DirectChannelState>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let row = sqlx::query(
                    "SELECT room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at
                     FROM direct_channel_state
                     WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(direct_state_from_sqlite))
            }
            PoolRef::Postgres(p) => {
                let row = sqlx::query(
                    "SELECT room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at
                     FROM direct_channel_state
                     WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(row.as_ref().map(direct_state_from_pg))
            }
        }
    }

    pub async fn upsert_direct_channel_state(
        &self,
        state: &DirectChannelState,
    ) -> Result<DirectChannelState, DomainError> {
        let updated_at = state.updated_at;
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let ts = format_ts(updated_at);
                sqlx::query(
                    "INSERT INTO direct_channel_state (room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT(room_id, channel_id) DO UPDATE SET
                         runtime = excluded.runtime,
                         model = excluded.model,
                         reasoning_effort = excluded.reasoning_effort,
                         member_id = excluded.member_id,
                         session_id = excluded.session_id,
                         updated_at = excluded.updated_at",
                )
                .bind(&state.room_id)
                .bind(&state.channel_id)
                .bind(&state.runtime)
                .bind(&state.model)
                .bind(&state.reasoning_effort)
                .bind(&state.member_id)
                .bind(&state.session_id)
                .bind(&ts)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, &state.room_id, &state.channel_id).await?;
                sqlx::query(
                    "INSERT INTO direct_channel_state (room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                     ON CONFLICT(room_id, channel_id) DO UPDATE SET
                         runtime = excluded.runtime,
                         model = excluded.model,
                         reasoning_effort = excluded.reasoning_effort,
                         member_id = excluded.member_id,
                         session_id = excluded.session_id,
                         updated_at = excluded.updated_at",
                )
                .bind(&state.room_id)
                .bind(&state.channel_id)
                .bind(&state.runtime)
                .bind(&state.model)
                .bind(&state.reasoning_effort)
                .bind(&state.member_id)
                .bind(&state.session_id)
                .bind(updated_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(state.clone())
    }

    pub async fn clear_direct_channel_state(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<bool, DomainError> {
        let affected = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let affected = sqlx::query(
                    "DELETE FROM direct_channel_state WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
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
                    "DELETE FROM direct_channel_state WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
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

    /// Atomically update a direct-chat channel's active agent/model selection, ensuring its
    /// implicit agent member & session record exist (reusing an existing active member bound to
    /// the same `session_id` and preserving prior agent members so historical messages keep
    /// valid FKs), and optionally appending a `system_notice` message.
    pub async fn switch_direct_channel_agent_atomic(
        &self,
        req: &DirectAgentSwitchRequest,
    ) -> Result<DirectAgentSwitchOutcome, DomainError> {
        let now = req.now;
        let room_id = req.room_id.as_str();
        let channel_id = req.channel_id.as_str();

        let (outcome, should_notify) = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let ts = format_ts(now);

                let previous_state = sqlx::query(
                    "SELECT room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at
                     FROM direct_channel_state WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .as_ref()
                .map(direct_state_from_sqlite);

                let mut member: Option<Member> = None;
                let mut notified = false;

                if let Some(ref sid) = req.session_id {
                    let sess = Session {
                        id: sid.clone(),
                        name: req
                            .session_name
                            .clone()
                            .unwrap_or_else(|| req.member_name.clone()),
                        provider: req.runtime.clone(),
                        runtime: req.runtime.clone(),
                        model: req.model.clone(),
                        reasoning_effort: req.reasoning_effort.clone(),
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: req.runtime == "codex",
                    };
                    sqlx::query(
                        "INSERT INTO sessions (id, room_id, name, provider, runtime, model, reasoning_effort, presence, observed_at)
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                         ON CONFLICT(room_id, id) DO UPDATE SET
                             name = excluded.name,
                             provider = excluded.provider,
                             runtime = excluded.runtime,
                             model = excluded.model,
                             reasoning_effort = excluded.reasoning_effort,
                             presence = excluded.presence,
                             observed_at = excluded.observed_at,
                             updated_at = excluded.observed_at",
                    )
                    .bind(&sess.id)
                    .bind(room_id)
                    .bind(&sess.name)
                    .bind(&sess.provider)
                    .bind(&sess.runtime)
                    .bind(&sess.model)
                    .bind(&sess.reasoning_effort)
                    .bind(sess.presence.as_str())
                    .bind(&ts)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    append_room_event_sqlite_conn(
                        &mut tx, room_id, channel_id, "session", &sess.id, None, now,
                    )
                    .await?;
                    notified = true;

                    let existing_member_row = sqlx::query(
                        "SELECT id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                         FROM members
                         WHERE room_id = ? AND channel_id = ? AND session_id = ? AND is_deleted = 0
                         LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(sid)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    if let Some(row) = existing_member_row {
                        let mid: String = row.get("id");
                        sqlx::query(
                            "UPDATE members SET presence = 'available', activity_source = ?, observed_at = ?, updated_at = ?
                             WHERE room_id = ? AND channel_id = ? AND id = ?",
                        )
                        .bind(&req.runtime)
                        .bind(&ts)
                        .bind(&ts)
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(&mid)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        member = Some(Member {
                            id: mid,
                            kind: MemberKind::Agent,
                            session_id: row.get("session_id"),
                            group_id: row.get("group_id"),
                            name: row.get("name"),
                            initials: row.get("initials"),
                            presence: Presence::Available,
                            activity: row.get("activity"),
                            activity_source: req.runtime.clone(),
                            observed_at: Some(now),
                            deleted_at: None,
                            hosting_mode: HostingMode::Managed,
                            last_external_seen_at: row
                                .get::<Option<String>, _>("last_external_seen_at")
                                .map(|s| parse_ts(&s)),
                        });
                    } else {
                        let existing_names: Vec<String> = sqlx::query_scalar(
                            "SELECT name FROM members WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        let name_set: HashSet<String> = existing_names.into_iter().collect();
                        let unique_name = pick_unique_member_name(&req.member_name, &name_set);
                        let initials = member_initials(&unique_name);
                        let new_member = Member {
                            id: new_tsid(),
                            kind: MemberKind::Agent,
                            session_id: Some(sid.clone()),
                            group_id: None,
                            name: unique_name,
                            initials,
                            presence: Presence::Available,
                            activity: String::new(),
                            activity_source: req.runtime.clone(),
                            observed_at: Some(now),
                            deleted_at: None,
                            hosting_mode: HostingMode::Managed,
                            last_external_seen_at: None,
                        };
                        sqlx::query(
                            "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                             VALUES (?, ?, ?, ?, NULL, ?, 'agent', ?, 'available', '', ?, ?, 'managed', NULL, ?, 0)",
                        )
                        .bind(&new_member.id)
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(&new_member.session_id)
                        .bind(&new_member.name)
                        .bind(&new_member.initials)
                        .bind(&new_member.activity_source)
                        .bind(&ts)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        append_room_event_sqlite_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            "member",
                            &new_member.id,
                            None,
                            now,
                        )
                        .await?;
                        member = Some(new_member);
                    }
                }

                let state = DirectChannelState {
                    room_id: room_id.to_string(),
                    channel_id: channel_id.to_string(),
                    runtime: req.runtime.clone(),
                    model: req.model.clone(),
                    reasoning_effort: req.reasoning_effort.clone(),
                    member_id: member.as_ref().map(|m| m.id.clone()),
                    session_id: req.session_id.clone(),
                    updated_at: now,
                };
                sqlx::query(
                    "INSERT INTO direct_channel_state (room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT(room_id, channel_id) DO UPDATE SET
                         runtime = excluded.runtime,
                         model = excluded.model,
                         reasoning_effort = excluded.reasoning_effort,
                         member_id = excluded.member_id,
                         session_id = excluded.session_id,
                         updated_at = excluded.updated_at",
                )
                .bind(&state.room_id)
                .bind(&state.channel_id)
                .bind(&state.runtime)
                .bind(&state.model)
                .bind(&state.reasoning_effort)
                .bind(&state.member_id)
                .bind(&state.session_id)
                .bind(&ts)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut notice_message = None;
                if let Some(ref notice_text) = req.notice_content {
                    if let Some(ref m) = member {
                        let max_seq: Option<i64> = sqlx::query_scalar(
                            "SELECT MAX(seq) FROM messages WHERE room_id = ? AND channel_id = ?",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        let msg = Message {
                            id: new_tsid(),
                            publication_id: None,
                            seq: max_seq.unwrap_or(0) + 1,
                            sender_id: m.id.clone(),
                            sender_name: m.name.clone(),
                            sender_channel_id: None,
                            sender_channel_name: None,
                            content: notice_text.clone(),
                            capabilities: vec![],
                            mentioned_member_ids: vec![],
                            mentioned_group_ids: vec![],
                            group_mentions: vec![],
                            recipient_ids: vec![],
                            reply_to_message_id: None,
                            created_at: now,
                            deliveries: vec![],
                            message_kind: MessageKind::SystemNotice,
                            direct_meta: req.notice_meta.clone(),
                        };
                        insert_message_sqlite_conn(&mut tx, room_id, channel_id, &msg).await?;
                        append_room_event_sqlite_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            "message",
                            &msg.id,
                            Some(&msg.id),
                            now,
                        )
                        .await?;
                        notice_message = Some(msg);
                        notified = true;
                    }
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                (
                    DirectAgentSwitchOutcome {
                        state,
                        member,
                        notice_message,
                        previous_state,
                    },
                    notified,
                )
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;

                let previous_state = sqlx::query(
                    "SELECT room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at
                     FROM direct_channel_state WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .as_ref()
                .map(direct_state_from_pg);

                let mut member: Option<Member> = None;
                let mut notified = false;

                if let Some(ref sid) = req.session_id {
                    let sess = Session {
                        id: sid.clone(),
                        name: req
                            .session_name
                            .clone()
                            .unwrap_or_else(|| req.member_name.clone()),
                        provider: req.runtime.clone(),
                        runtime: req.runtime.clone(),
                        model: req.model.clone(),
                        reasoning_effort: req.reasoning_effort.clone(),
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: req.runtime == "codex",
                    };
                    sqlx::query(
                        "INSERT INTO sessions (id, room_id, name, provider, runtime, model, reasoning_effort, presence, observed_at)
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                         ON CONFLICT(room_id, id) DO UPDATE SET
                             name = excluded.name,
                             provider = excluded.provider,
                             runtime = excluded.runtime,
                             model = excluded.model,
                             reasoning_effort = excluded.reasoning_effort,
                             presence = excluded.presence,
                             observed_at = excluded.observed_at,
                             updated_at = excluded.observed_at",
                    )
                    .bind(&sess.id)
                    .bind(room_id)
                    .bind(&sess.name)
                    .bind(&sess.provider)
                    .bind(&sess.runtime)
                    .bind(&sess.model)
                    .bind(&sess.reasoning_effort)
                    .bind(sess.presence.as_str())
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    append_room_event_pg_conn(
                        &mut tx, room_id, channel_id, "session", &sess.id, None, now,
                    )
                    .await?;
                    notified = true;

                    let existing_member_row = sqlx::query(
                        "SELECT id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, deleted_at, hosting_mode, last_external_seen_at
                         FROM members
                         WHERE room_id = $1 AND channel_id = $2 AND session_id = $3 AND NOT is_deleted
                         LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(sid)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    if let Some(row) = existing_member_row {
                        let mid: String = row.get("id");
                        sqlx::query(
                            "UPDATE members SET presence = 'available', activity_source = $1, observed_at = $2, updated_at = $2
                             WHERE room_id = $3 AND channel_id = $4 AND id = $5",
                        )
                        .bind(&req.runtime)
                        .bind(now)
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(&mid)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        member = Some(Member {
                            id: mid,
                            kind: MemberKind::Agent,
                            session_id: row.get("session_id"),
                            group_id: row.get("group_id"),
                            name: row.get("name"),
                            initials: row.get("initials"),
                            presence: Presence::Available,
                            activity: row.get("activity"),
                            activity_source: req.runtime.clone(),
                            observed_at: Some(now),
                            deleted_at: None,
                            hosting_mode: HostingMode::Managed,
                            last_external_seen_at: row.get("last_external_seen_at"),
                        });
                    } else {
                        let existing_names: Vec<String> = sqlx::query_scalar(
                            "SELECT name FROM members WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        let name_set: HashSet<String> = existing_names.into_iter().collect();
                        let unique_name = pick_unique_member_name(&req.member_name, &name_set);
                        let initials = member_initials(&unique_name);
                        let new_member = Member {
                            id: new_tsid(),
                            kind: MemberKind::Agent,
                            session_id: Some(sid.clone()),
                            group_id: None,
                            name: unique_name,
                            initials,
                            presence: Presence::Available,
                            activity: String::new(),
                            activity_source: req.runtime.clone(),
                            observed_at: Some(now),
                            deleted_at: None,
                            hosting_mode: HostingMode::Managed,
                            last_external_seen_at: None,
                        };
                        sqlx::query(
                            "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                             VALUES ($1, $2, $3, $4, NULL, $5, 'agent', $6, 'available', '', $7, $8, 'managed', NULL, $8, false)",
                        )
                        .bind(&new_member.id)
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(&new_member.session_id)
                        .bind(&new_member.name)
                        .bind(&new_member.initials)
                        .bind(&new_member.activity_source)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        append_room_event_pg_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            "member",
                            &new_member.id,
                            None,
                            now,
                        )
                        .await?;
                        member = Some(new_member);
                    }
                }

                let state = DirectChannelState {
                    room_id: room_id.to_string(),
                    channel_id: channel_id.to_string(),
                    runtime: req.runtime.clone(),
                    model: req.model.clone(),
                    reasoning_effort: req.reasoning_effort.clone(),
                    member_id: member.as_ref().map(|m| m.id.clone()),
                    session_id: req.session_id.clone(),
                    updated_at: now,
                };
                sqlx::query(
                    "INSERT INTO direct_channel_state (room_id, channel_id, runtime, model, reasoning_effort, member_id, session_id, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                     ON CONFLICT(room_id, channel_id) DO UPDATE SET
                         runtime = excluded.runtime,
                         model = excluded.model,
                         reasoning_effort = excluded.reasoning_effort,
                         member_id = excluded.member_id,
                         session_id = excluded.session_id,
                         updated_at = excluded.updated_at",
                )
                .bind(&state.room_id)
                .bind(&state.channel_id)
                .bind(&state.runtime)
                .bind(&state.model)
                .bind(&state.reasoning_effort)
                .bind(&state.member_id)
                .bind(&state.session_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let mut notice_message = None;
                if let Some(ref notice_text) = req.notice_content {
                    if let Some(ref m) = member {
                        let max_seq: Option<i64> = sqlx::query_scalar(
                            "SELECT MAX(seq) FROM messages WHERE room_id = $1 AND channel_id = $2",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        let msg = Message {
                            id: new_tsid(),
                            publication_id: None,
                            seq: max_seq.unwrap_or(0) + 1,
                            sender_id: m.id.clone(),
                            sender_name: m.name.clone(),
                            sender_channel_id: None,
                            sender_channel_name: None,
                            content: notice_text.clone(),
                            capabilities: vec![],
                            mentioned_member_ids: vec![],
                            mentioned_group_ids: vec![],
                            group_mentions: vec![],
                            recipient_ids: vec![],
                            reply_to_message_id: None,
                            created_at: now,
                            deliveries: vec![],
                            message_kind: MessageKind::SystemNotice,
                            direct_meta: req.notice_meta.clone(),
                        };
                        insert_message_pg_conn(&mut tx, room_id, channel_id, &msg).await?;
                        append_room_event_pg_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            "message",
                            &msg.id,
                            Some(&msg.id),
                            now,
                        )
                        .await?;
                        notice_message = Some(msg);
                        notified = true;
                    }
                }

                tx.commit().await.map_err(map_sqlx_error)?;
                (
                    DirectAgentSwitchOutcome {
                        state,
                        member,
                        notice_message,
                        previous_state,
                    },
                    notified,
                )
            }
        };

        if should_notify {
            self.notify_channel_event(channel_id);
        }
        Ok(outcome)
    }

    /// Atomically persist a direct-chat user message, assistant reply (with `direct_meta`),
    /// or `system_notice` message with monotonic `seq`, `publication_id` replay idempotency,
    /// and post-commit `room_events` broadcast.
    pub async fn publish_direct_message_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &mut Message,
    ) -> Result<PublishOutcome, DomainError> {
        self.publish_message_atomic(room_id, channel_id, message)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{migrate_sqlite, open_sqlite_pool};
    use conflua_domain::models::{Channel, ChannelStatus, WorkspaceKind};
    use tempfile::tempdir;

    async fn setup_direct_storage() -> (tempfile::TempDir, Storage, String, String, String) {
        let dir = tempdir().unwrap();
        let db = dir.path().join("direct-state.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let chats_dir = dir.path().join("chats");
        let room = storage
            .ensure_default_direct_room(&chats_dir)
            .await
            .unwrap();
        let ch = storage
            .list_channels(&room.id, Some("active"))
            .await
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        let human = storage
            .list_members(&room.id, &ch.id, false)
            .await
            .unwrap()
            .into_iter()
            .find(|m| m.kind == MemberKind::Human)
            .unwrap();
        (dir, storage, room.id, ch.id, human.id)
    }

    #[tokio::test]
    async fn direct_channel_state_crud_and_clear_roundtrip() {
        let (_dir, storage, room_id, ch_id, _human_id) = setup_direct_storage().await;
        assert!(storage
            .get_direct_channel_state(&room_id, &ch_id)
            .await
            .unwrap()
            .is_none());

        let now = Utc::now();
        let st = DirectChannelState {
            room_id: room_id.clone(),
            channel_id: ch_id.clone(),
            runtime: "codex".into(),
            model: Some("gpt-5.4".into()),
            reasoning_effort: Some("high".into()),
            member_id: None,
            session_id: None,
            updated_at: now,
        };
        storage.upsert_direct_channel_state(&st).await.unwrap();
        let loaded = storage
            .get_direct_channel_state(&room_id, &ch_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.runtime, "codex");
        assert_eq!(loaded.model.as_deref(), Some("gpt-5.4"));
        assert_eq!(loaded.reasoning_effort.as_deref(), Some("high"));

        assert!(storage
            .clear_direct_channel_state(&room_id, &ch_id)
            .await
            .unwrap());
        assert!(!storage
            .clear_direct_channel_state(&room_id, &ch_id)
            .await
            .unwrap());
        assert!(storage
            .get_direct_channel_state(&room_id, &ch_id)
            .await
            .unwrap()
            .is_none());
        storage.pool().close().await;
    }

    #[tokio::test]
    async fn switch_direct_agent_reuses_member_preserves_history_and_dedups_names() {
        let (_dir, storage, room_id, ch_id, human_id) = setup_direct_storage().await;
        let now = Utc::now();

        // 1. First bind creates implicit Codex member & session.
        let out1 = storage
            .switch_direct_channel_agent_atomic(&DirectAgentSwitchRequest {
                room_id: room_id.clone(),
                channel_id: ch_id.clone(),
                runtime: "codex".into(),
                model: Some("gpt-5.4".into()),
                reasoning_effort: Some("high".into()),
                session_id: Some("sess-codex-1".into()),
                session_name: Some("Codex".into()),
                member_name: "Codex".into(),
                notice_content: None,
                notice_meta: None,
                now,
            })
            .await
            .unwrap();
        let m_codex_1 = out1.member.unwrap();
        assert!(out1.previous_state.is_none());
        assert!(out1.notice_message.is_none());
        assert_eq!(m_codex_1.name, "Codex");

        // Publish user message and assistant reply with direct_meta.
        let mut user_msg = Message {
            id: new_tsid(),
            publication_id: Some("direct-u1".into()),
            seq: 0,
            sender_id: human_id.clone(),
            sender_name: "用户".into(),
            sender_channel_id: None,
            sender_channel_name: None,
            content: "hello".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![],
            message_kind: MessageKind::Chat,
            direct_meta: None,
        };
        let mut reply_msg = Message {
            id: new_tsid(),
            publication_id: Some("direct-a1".into()),
            seq: 0,
            sender_id: m_codex_1.id.clone(),
            sender_name: m_codex_1.name.clone(),
            sender_channel_id: None,
            sender_channel_name: None,
            content: "world".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![],
            message_kind: MessageKind::Chat,
            direct_meta: Some(DirectMessageMeta {
                runtime: Some("codex".into()),
                model: Some("gpt-5.4".into()),
                reasoning_effort: Some("high".into()),
                turn_id: Some("turn-1".into()),
                turn_status: Some("completed".into()),
                notice_kind: None,
                previous_runtime: None,
                previous_model: None,
                ..Default::default()
            }),
        };
        storage
            .publish_direct_message_atomic(&room_id, &ch_id, &mut user_msg)
            .await
            .unwrap();
        storage
            .publish_direct_message_atomic(&room_id, &ch_id, &mut reply_msg)
            .await
            .unwrap();

        // 2. Same session model change reuses the exact same implicit member.
        let out_reuse = storage
            .switch_direct_channel_agent_atomic(&DirectAgentSwitchRequest {
                room_id: room_id.clone(),
                channel_id: ch_id.clone(),
                runtime: "codex".into(),
                model: Some("gpt-5.4-mini".into()),
                reasoning_effort: Some("medium".into()),
                session_id: Some("sess-codex-1".into()),
                session_name: Some("Codex".into()),
                member_name: "Codex".into(),
                notice_content: None,
                notice_meta: None,
                now,
            })
            .await
            .unwrap();
        assert_eq!(out_reuse.member.unwrap().id, m_codex_1.id);
        assert_eq!(out_reuse.state.model.as_deref(), Some("gpt-5.4-mini"));

        // 3. Switch to Claude with system_notice message preserving prior history.
        let out_claude = storage
            .switch_direct_channel_agent_atomic(&DirectAgentSwitchRequest {
                room_id: room_id.clone(),
                channel_id: ch_id.clone(),
                runtime: "claude".into(),
                model: Some("claude-sonnet-4".into()),
                reasoning_effort: Some("high".into()),
                session_id: Some("sess-claude-1".into()),
                session_name: Some("Claude".into()),
                member_name: "Claude".into(),
                notice_content: Some("Switched to Claude · new context".into()),
                notice_meta: Some(DirectMessageMeta {
                    runtime: Some("claude".into()),
                    model: Some("claude-sonnet-4".into()),
                    reasoning_effort: Some("high".into()),
                    turn_id: None,
                    turn_status: None,
                    notice_kind: Some("agent_switched".into()),
                    previous_runtime: Some("codex".into()),
                    previous_model: Some("gpt-5.4-mini".into()),
                    ..Default::default()
                }),
                now,
            })
            .await
            .unwrap();
        assert_eq!(out_claude.previous_state.unwrap().runtime.as_str(), "codex");
        let notice = out_claude.notice_message.unwrap();
        assert_eq!(notice.message_kind, MessageKind::SystemNotice);
        assert_eq!(notice.seq, 3);

        // 4. Switch back to Codex with a new session: auto-dedups member name without conflict.
        let out_codex_2 = storage
            .switch_direct_channel_agent_atomic(&DirectAgentSwitchRequest {
                room_id: room_id.clone(),
                channel_id: ch_id.clone(),
                runtime: "codex".into(),
                model: Some("gpt-5.4".into()),
                reasoning_effort: Some("high".into()),
                session_id: Some("sess-codex-2".into()),
                session_name: Some("Codex".into()),
                member_name: "Codex".into(),
                notice_content: Some("Switched to Codex · new context".into()),
                notice_meta: None,
                now,
            })
            .await
            .unwrap();
        assert_eq!(out_codex_2.member.unwrap().name, "Codex-2");

        // All 4 messages remain intact and readable with accurate message_kind and direct_meta.
        let msgs = storage
            .select_message_window(
                &room_id,
                &ch_id,
                &crate::repo::MessageFilter {
                    limit: 50,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[0].message_kind, MessageKind::Chat);
        assert!(msgs[0].direct_meta.is_none());
        let user_json = serde_json::to_value(&msgs[0]).unwrap();
        assert!(user_json.get("messageKind").is_none());
        assert!(user_json.get("directMeta").is_none());

        assert_eq!(msgs[1].message_kind, MessageKind::Chat);
        assert_eq!(
            msgs[1].direct_meta.as_ref().unwrap().turn_id.as_deref(),
            Some("turn-1")
        );
        assert_eq!(msgs[2].message_kind, MessageKind::SystemNotice);
        assert_eq!(
            msgs[2].direct_meta.as_ref().unwrap().notice_kind.as_deref(),
            Some("agent_switched")
        );
        assert_eq!(msgs[3].message_kind, MessageKind::SystemNotice);

        // 5. Archived channel rejects agent switch with 409 channel_archived.
        storage
            .insert_channel(&Channel {
                id: "c_arch_direct".into(),
                room_id: room_id.clone(),
                name: "arch".into(),
                description: String::new(),
                working_path: "/tmp/arch".into(),
                is_default: false,
                status: ChannelStatus::Archived,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: Some(now),
            })
            .await
            .unwrap();
        let err = storage
            .switch_direct_channel_agent_atomic(&DirectAgentSwitchRequest {
                room_id: room_id.clone(),
                channel_id: "c_arch_direct".into(),
                runtime: "codex".into(),
                model: None,
                reasoning_effort: None,
                session_id: Some("sess-arch".into()),
                session_name: None,
                member_name: "Codex".into(),
                notice_content: None,
                notice_meta: None,
                now,
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, "channel_archived");

        storage.pool().close().await;
    }
}
