use std::path::Path;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    Channel, ChannelStatus, HostingMode, Member, MemberKind, Presence, Room, RoomKind,
    WorkspaceKind,
};
use conflua_domain::tsid::new_tsid;
use sqlx::{Postgres, Row, Sqlite, Transaction};

use super::{room_from_pg, room_from_sqlite, workspace_path_identity};
use crate::pool::DbPool;
use crate::repo::locks::{
    begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_room_pg, lock_workspace_pg,
};
use crate::repo::{format_ts, map_sqlx_error, Storage};

pub const DEFAULT_DIRECT_ROOM_NAME: &str = "Chats";
const DEFAULT_CHANNEL_NAME: &str = "默认";
const DEFAULT_HUMAN_MEMBER_NAME: &str = "用户";
const PG_DIRECT_ROOM_LOCK_KEY: &str = "__conflua_default_direct_room__";

fn strip_windows_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("\\\\?\\") {
        if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("unc\\") {
            return format!("\\\\{}", &rest[4..]);
        }
        return rest.to_string();
    }
    if let Some(rest) = raw.strip_prefix("//?/") {
        if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("unc/") {
            return format!("//{}", &rest[4..]);
        }
        return rest.to_string();
    }
    raw.to_string()
}

fn has_windows_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn normalize_dir_lexical(raw: &str) -> String {
    let stripped = strip_windows_verbatim_prefix(raw.trim());
    let replaced = stripped.trim().replace('\\', "/");
    if has_windows_drive(&replaced) {
        let drive = &replaced[..2];
        let rest = if replaced.len() >= 3 && replaced.as_bytes()[2] == b'/' {
            &replaced[3..]
        } else {
            &replaced[2..]
        };
        let mut parts: Vec<&str> = Vec::new();
        for seg in rest.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                other => parts.push(other),
            }
        }
        if parts.is_empty() {
            format!("{drive}/")
        } else {
            format!("{drive}/{}", parts.join("/"))
        }
    } else if replaced.starts_with('/') {
        let mut parts: Vec<&str> = Vec::new();
        for seg in replaced.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                other => parts.push(other),
            }
        }
        if parts.is_empty() {
            "/".to_string()
        } else {
            format!("/{}", parts.join("/"))
        }
    } else {
        replaced.trim_end_matches('/').to_string()
    }
}

fn resolve_chats_dir_paths(chats_dir: &Path) -> Result<(String, Vec<String>), DomainError> {
    std::fs::create_dir_all(chats_dir).map_err(|err| {
        DomainError::internal(
            "chats_dir_init_failed",
            format!("无法创建默认对话目录 {}: {err}", chats_dir.display()),
        )
    })?;
    let lexical_norm = normalize_dir_lexical(&chats_dir.to_string_lossy());
    let canon_norm = std::fs::canonicalize(chats_dir)
        .map(|p| normalize_dir_lexical(&p.to_string_lossy()))
        .unwrap_or_else(|_| lexical_norm.clone());

    let canon_id = workspace_path_identity(&canon_norm);
    let lexical_id = workspace_path_identity(&lexical_norm);
    let mut identities = vec![canon_id.clone()];
    if lexical_id != canon_id {
        identities.push(lexical_id);
    }
    identities.sort();
    Ok((canon_norm, identities))
}

fn build_default_human_member() -> Member {
    Member {
        id: new_tsid(),
        kind: MemberKind::Human,
        session_id: None,
        group_id: None,
        name: DEFAULT_HUMAN_MEMBER_NAME.to_string(),
        initials: DEFAULT_HUMAN_MEMBER_NAME.to_string(),
        presence: Presence::Available,
        activity: String::new(),
        activity_source: "user".to_string(),
        observed_at: None,
        deleted_at: None,
        hosting_mode: HostingMode::Managed,
        last_external_seen_at: None,
    }
}

fn build_default_channel(room_id: &str, working_path: &str, now: DateTime<Utc>) -> Channel {
    Channel {
        id: new_tsid(),
        room_id: room_id.to_string(),
        name: DEFAULT_CHANNEL_NAME.to_string(),
        description: String::new(),
        working_path: working_path.to_string(),
        is_default: true,
        status: ChannelStatus::Active,
        workspace_kind: WorkspaceKind::Existing,
        branch: None,
        base_branch: None,
        base_commit: None,
        created_at: Some(now),
        archived_at: None,
    }
}

async fn ensure_default_channel_and_human_sqlite(
    tx: &mut Transaction<'_, Sqlite>,
    room_id: &str,
    working_path: &str,
    now: DateTime<Utc>,
) -> Result<(String, bool), DomainError> {
    let ts = format_ts(now);
    let existing = sqlx::query(
        "SELECT id, status, is_deleted FROM channels WHERE room_id = ? AND is_default = 1 LIMIT 1",
    )
    .bind(room_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_sqlx_error)?;

    let (ch_id, mut notified) = match existing {
        Some(row) => {
            let cid: String = row.get("id");
            let status: String = row.get("status");
            let is_deleted: i64 = row.get("is_deleted");
            let mut changed = false;
            if is_deleted != 0 || status != ChannelStatus::Active.as_str() {
                sqlx::query(
                    "UPDATE channels
                     SET status = 'active', archived_at = NULL, is_deleted = 0, deleted_at = NULL, updated_at = ?
                     WHERE room_id = ? AND id = ?",
                )
                .bind(&ts)
                .bind(room_id)
                .bind(&cid)
                .execute(&mut **tx)
                .await
                .map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, 'channel', ?, NULL, ?)",
                )
                .bind(room_id)
                .bind(&cid)
                .bind(&cid)
                .bind(&ts)
                .execute(&mut **tx)
                .await
                .map_err(map_sqlx_error)?;
                changed = true;
            }
            (cid, changed)
        }
        None => {
            let ch = build_default_channel(room_id, working_path, now);
            sqlx::query(
                "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                 VALUES (?, ?, ?, ?, NULL, 1, 'active', 'existing', NULL, NULL, NULL, ?, 0)",
            )
            .bind(&ch.id)
            .bind(room_id)
            .bind(&ch.name)
            .bind(&ch.description)
            .bind(&ts)
            .execute(&mut **tx)
            .await
            .map_err(map_sqlx_error)?;
            sqlx::query(
                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                 VALUES (?, ?, 'channel', ?, NULL, ?)",
            )
            .bind(room_id)
            .bind(&ch.id)
            .bind(&ch.id)
            .bind(&ts)
            .execute(&mut **tx)
            .await
            .map_err(map_sqlx_error)?;
            (ch.id, true)
        }
    };

    let existing_human = sqlx::query(
        "SELECT id, is_deleted FROM members WHERE room_id = ? AND channel_id = ? AND kind = 'human' LIMIT 1",
    )
    .bind(room_id)
    .bind(&ch_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_sqlx_error)?;

    match existing_human {
        Some(row) => {
            let human_id: String = row.get("id");
            let is_deleted: i64 = row.get("is_deleted");
            if is_deleted != 0 {
                sqlx::query(
                    "UPDATE members
                     SET session_id = NULL, group_id = NULL, presence = 'available',
                         activity = '', activity_source = 'user', hosting_mode = 'managed',
                         is_deleted = 0, deleted_at = NULL, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(&ts)
                .bind(room_id)
                .bind(&ch_id)
                .bind(&human_id)
                .execute(&mut **tx)
                .await
                .map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES (?, ?, 'member', ?, NULL, ?)",
                )
                .bind(room_id)
                .bind(&ch_id)
                .bind(&human_id)
                .bind(&ts)
                .execute(&mut **tx)
                .await
                .map_err(map_sqlx_error)?;
                notified = true;
            }
        }
        None => {
            let human = build_default_human_member();
            sqlx::query(
                "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                 VALUES (?, ?, ?, NULL, NULL, ?, 'human', ?, 'available', '', 'user', NULL, 'managed', NULL, ?, 0)",
            )
            .bind(&human.id)
            .bind(room_id)
            .bind(&ch_id)
            .bind(&human.name)
            .bind(&human.initials)
            .bind(&ts)
            .execute(&mut **tx)
            .await
            .map_err(map_sqlx_error)?;
            sqlx::query(
                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                 VALUES (?, ?, 'member', ?, NULL, ?)",
            )
            .bind(room_id)
            .bind(&ch_id)
            .bind(&human.id)
            .bind(&ts)
            .execute(&mut **tx)
            .await
            .map_err(map_sqlx_error)?;
            notified = true;
        }
    }

    Ok((ch_id, notified))
}

async fn ensure_default_channel_and_human_pg(
    tx: &mut Transaction<'_, Postgres>,
    room_id: &str,
    working_path: &str,
    now: DateTime<Utc>,
) -> Result<(String, bool), DomainError> {
    let existing = sqlx::query(
        "SELECT id, status, is_deleted FROM channels WHERE room_id = $1 AND is_default LIMIT 1",
    )
    .bind(room_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_sqlx_error)?;

    let (ch_id, mut notified) = match existing {
        Some(row) => {
            let cid: String = row.get("id");
            let status: String = row.get("status");
            let is_deleted: bool = row.get("is_deleted");
            lock_channel_pg(tx, room_id, &cid).await?;
            let mut changed = false;
            if is_deleted || status != ChannelStatus::Active.as_str() {
                sqlx::query(
                    "UPDATE channels
                     SET status = 'active', archived_at = NULL, is_deleted = false, deleted_at = NULL, updated_at = $1
                     WHERE room_id = $2 AND id = $3",
                )
                .bind(now)
                .bind(room_id)
                .bind(&cid)
                .execute(&mut **tx)
                .await
                .map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, 'channel', $3, NULL, $4)",
                )
                .bind(room_id)
                .bind(&cid)
                .bind(&cid)
                .bind(now)
                .execute(&mut **tx)
                .await
                .map_err(map_sqlx_error)?;
                changed = true;
            }
            (cid, changed)
        }
        None => {
            let ch = build_default_channel(room_id, working_path, now);
            sqlx::query(
                "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                 VALUES ($1, $2, $3, $4, NULL, true, 'active', 'existing', NULL, NULL, NULL, $5, false)",
            )
            .bind(&ch.id)
            .bind(room_id)
            .bind(&ch.name)
            .bind(&ch.description)
            .bind(now)
            .execute(&mut **tx)
            .await
            .map_err(map_sqlx_error)?;
            sqlx::query(
                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                 VALUES ($1, $2, 'channel', $3, NULL, $4)",
            )
            .bind(room_id)
            .bind(&ch.id)
            .bind(&ch.id)
            .bind(now)
            .execute(&mut **tx)
            .await
            .map_err(map_sqlx_error)?;
            (ch.id, true)
        }
    };

    let existing_human = sqlx::query(
        "SELECT id, is_deleted FROM members WHERE room_id = $1 AND channel_id = $2 AND kind = 'human' LIMIT 1",
    )
    .bind(room_id)
    .bind(&ch_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_sqlx_error)?;

    match existing_human {
        Some(row) => {
            let human_id: String = row.get("id");
            let is_deleted: bool = row.get("is_deleted");
            if is_deleted {
                sqlx::query(
                    "UPDATE members
                     SET session_id = NULL, group_id = NULL, presence = 'available',
                         activity = '', activity_source = 'user', hosting_mode = 'managed',
                         is_deleted = false, deleted_at = NULL, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4",
                )
                .bind(now)
                .bind(room_id)
                .bind(&ch_id)
                .bind(&human_id)
                .execute(&mut **tx)
                .await
                .map_err(map_sqlx_error)?;
                sqlx::query(
                    "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                     VALUES ($1, $2, 'member', $3, NULL, $4)",
                )
                .bind(room_id)
                .bind(&ch_id)
                .bind(&human_id)
                .bind(now)
                .execute(&mut **tx)
                .await
                .map_err(map_sqlx_error)?;
                notified = true;
            }
        }
        None => {
            let human = build_default_human_member();
            sqlx::query(
                "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                 VALUES ($1, $2, $3, NULL, NULL, $4, 'human', $5, 'available', '', 'user', NULL, 'managed', NULL, $6, false)",
            )
            .bind(&human.id)
            .bind(room_id)
            .bind(&ch_id)
            .bind(&human.name)
            .bind(&human.initials)
            .bind(now)
            .execute(&mut **tx)
            .await
            .map_err(map_sqlx_error)?;
            sqlx::query(
                "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                 VALUES ($1, $2, 'member', $3, NULL, $4)",
            )
            .bind(room_id)
            .bind(&ch_id)
            .bind(&human.id)
            .bind(now)
            .execute(&mut **tx)
            .await
            .map_err(map_sqlx_error)?;
            notified = true;
        }
    }

    Ok((ch_id, notified))
}

impl Storage {
    /// Ensure `<chats_dir>` exists and idempotently bootstrap the unique built-in
    /// direct-chat room (`room_kind = 'direct'`) along with its active default channel
    /// and fixed human member.
    ///
    /// If an active `project` room already points to the same normalized `chats_dir` path,
    /// it is smoothly promoted in place to `room_kind = 'direct'` with `repository_key = None`.
    pub async fn ensure_default_direct_room(&self, chats_dir: &Path) -> Result<Room, DomainError> {
        let (normalized_ws, match_identities) = resolve_chats_dir_paths(chats_dir)?;
        let now = Utc::now();

        let (room, notify_channel) = match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let existing_direct = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at, room_kind
                     FROM rooms WHERE room_kind = 'direct' AND is_deleted = 0 LIMIT 1",
                )
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let (mut room, notify_ch) = if let Some(row) = existing_direct {
                    let mut room = room_from_sqlite(&row);
                    room.repository_key = None;
                    let (ch_id, changed) = ensure_default_channel_and_human_sqlite(
                        &mut tx,
                        &room.id,
                        &room.workspace_path,
                        now,
                    )
                    .await?;
                    (room, changed.then_some(ch_id))
                } else {
                    let active_rooms = sqlx::query(
                        "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at, room_kind
                         FROM rooms WHERE is_deleted = 0 ORDER BY rowid ASC",
                    )
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    let legacy_match = active_rooms.iter().map(room_from_sqlite).find(|r| {
                        let normalized = normalize_dir_lexical(&r.workspace_path);
                        let id = workspace_path_identity(&normalized);
                        match_identities.contains(&id)
                    });

                    if let Some(mut room) = legacy_match {
                        let ts = format_ts(now);
                        sqlx::query(
                            "UPDATE rooms SET room_kind = 'direct', updated_at = ?
                             WHERE id = ? AND is_deleted = 0",
                        )
                        .bind(&ts)
                        .bind(&room.id)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        let (ch_id, _) = ensure_default_channel_and_human_sqlite(
                            &mut tx,
                            &room.id,
                            &room.workspace_path,
                            now,
                        )
                        .await?;
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES (?, ?, 'room', ?, NULL, ?)",
                        )
                        .bind(&room.id)
                        .bind(&ch_id)
                        .bind(&room.id)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        room.room_kind = RoomKind::Direct;
                        room.repository_key = None;
                        (room, Some(ch_id))
                    } else {
                        let room = Room {
                            id: new_tsid(),
                            name: DEFAULT_DIRECT_ROOM_NAME.to_string(),
                            workspace_path: normalized_ws.clone(),
                            raw_workspace_path: normalized_ws.clone(),
                            description: String::new(),
                            created_at: Some(now),
                            archived_at: None,
                            repository_key: None,
                            room_kind: RoomKind::Direct,
                        };
                        let default_ch = build_default_channel(&room.id, &room.workspace_path, now);
                        let human = build_default_human_member();
                        let ts = format_ts(now);

                        sqlx::query(
                            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, created_at, is_deleted)
                             VALUES (?, ?, ?, ?, ?, 'direct', ?, 0)",
                        )
                        .bind(&room.id)
                        .bind(&room.workspace_path)
                        .bind(&room.raw_workspace_path)
                        .bind(&room.name)
                        .bind(&room.description)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        sqlx::query(
                            "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                             VALUES (?, ?, ?, ?, NULL, 1, 'active', 'existing', NULL, NULL, NULL, ?, 0)",
                        )
                        .bind(&default_ch.id)
                        .bind(&room.id)
                        .bind(&default_ch.name)
                        .bind(&default_ch.description)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        sqlx::query(
                            "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                             VALUES (?, ?, ?, NULL, NULL, ?, 'human', ?, 'available', '', 'user', NULL, 'managed', NULL, ?, 0)",
                        )
                        .bind(&human.id)
                        .bind(&room.id)
                        .bind(&default_ch.id)
                        .bind(&human.name)
                        .bind(&human.initials)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES (?, ?, 'room', ?, NULL, ?)",
                        )
                        .bind(&room.id)
                        .bind(&default_ch.id)
                        .bind(&room.id)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES (?, ?, 'member', ?, NULL, ?)",
                        )
                        .bind(&room.id)
                        .bind(&default_ch.id)
                        .bind(&human.id)
                        .bind(&ts)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        (room, Some(default_ch.id))
                    }
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                room.repository_key = None;
                (room, notify_ch)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_workspace_pg(&mut tx, PG_DIRECT_ROOM_LOCK_KEY).await?;
                for identity in &match_identities {
                    lock_workspace_pg(&mut tx, identity).await?;
                }

                let existing_direct = sqlx::query(
                    "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at, room_kind
                     FROM rooms WHERE room_kind = 'direct' AND NOT is_deleted LIMIT 1",
                )
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                let (mut room, notify_ch) = if let Some(row) = existing_direct {
                    let mut room = room_from_pg(&row);
                    lock_room_pg(&mut tx, &room.id).await?;
                    room.repository_key = None;
                    let (ch_id, changed) = ensure_default_channel_and_human_pg(
                        &mut tx,
                        &room.id,
                        &room.workspace_path,
                        now,
                    )
                    .await?;
                    (room, changed.then_some(ch_id))
                } else {
                    let active_rooms = sqlx::query(
                        "SELECT id, name, workspace_path, raw_workspace_path, description, created_at, deleted_at, room_kind
                         FROM rooms WHERE NOT is_deleted ORDER BY insertion_order ASC",
                    )
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;

                    let legacy_match = active_rooms.iter().map(room_from_pg).find(|r| {
                        let normalized = normalize_dir_lexical(&r.workspace_path);
                        let id = workspace_path_identity(&normalized);
                        match_identities.contains(&id)
                    });

                    if let Some(mut room) = legacy_match {
                        lock_room_pg(&mut tx, &room.id).await?;
                        sqlx::query(
                            "UPDATE rooms SET room_kind = 'direct', updated_at = $1
                             WHERE id = $2 AND NOT is_deleted",
                        )
                        .bind(now)
                        .bind(&room.id)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        let (ch_id, _) = ensure_default_channel_and_human_pg(
                            &mut tx,
                            &room.id,
                            &room.workspace_path,
                            now,
                        )
                        .await?;
                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'room', $3, NULL, $4)",
                        )
                        .bind(&room.id)
                        .bind(&ch_id)
                        .bind(&room.id)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        room.room_kind = RoomKind::Direct;
                        room.repository_key = None;
                        (room, Some(ch_id))
                    } else {
                        let room = Room {
                            id: new_tsid(),
                            name: DEFAULT_DIRECT_ROOM_NAME.to_string(),
                            workspace_path: normalized_ws.clone(),
                            raw_workspace_path: normalized_ws.clone(),
                            description: String::new(),
                            created_at: Some(now),
                            archived_at: None,
                            repository_key: None,
                            room_kind: RoomKind::Direct,
                        };
                        let default_ch = build_default_channel(&room.id, &room.workspace_path, now);
                        let human = build_default_human_member();

                        sqlx::query(
                            "INSERT INTO rooms (id, workspace_path, raw_workspace_path, name, description, room_kind, created_at, is_deleted)
                             VALUES ($1, $2, $3, $4, $5, 'direct', $6, false)",
                        )
                        .bind(&room.id)
                        .bind(&room.workspace_path)
                        .bind(&room.raw_workspace_path)
                        .bind(&room.name)
                        .bind(&room.description)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        sqlx::query(
                            "INSERT INTO channels (id, room_id, name, description, worktree_path, is_default, status, workspace_kind, branch, base_branch, base_commit, created_at, is_deleted)
                             VALUES ($1, $2, $3, $4, NULL, true, 'active', 'existing', NULL, NULL, NULL, $5, false)",
                        )
                        .bind(&default_ch.id)
                        .bind(&room.id)
                        .bind(&default_ch.name)
                        .bind(&default_ch.description)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        sqlx::query(
                            "INSERT INTO members (id, room_id, channel_id, session_id, group_id, name, kind, initials, presence, activity, activity_source, observed_at, hosting_mode, last_external_seen_at, created_at, is_deleted)
                             VALUES ($1, $2, $3, NULL, NULL, $4, 'human', $5, 'available', '', 'user', NULL, 'managed', NULL, $6, false)",
                        )
                        .bind(&human.id)
                        .bind(&room.id)
                        .bind(&default_ch.id)
                        .bind(&human.name)
                        .bind(&human.initials)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'room', $3, NULL, $4)",
                        )
                        .bind(&room.id)
                        .bind(&default_ch.id)
                        .bind(&room.id)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        sqlx::query(
                            "INSERT INTO room_events (room_id, channel_id, kind, entity_id, message_id, created_at)
                             VALUES ($1, $2, 'member', $3, NULL, $4)",
                        )
                        .bind(&room.id)
                        .bind(&default_ch.id)
                        .bind(&human.id)
                        .bind(now)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                        (room, Some(default_ch.id))
                    }
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                room.repository_key = None;
                (room, notify_ch)
            }
        };

        if let Some(ch_id) = notify_channel {
            self.notify_channel_event(&ch_id);
        }
        Ok(room)
    }
}
