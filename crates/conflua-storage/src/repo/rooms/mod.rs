mod bootstrap;
mod channels;
mod crud;
mod events;
mod lifecycle;
mod members;
#[cfg(test)]
mod tests;

pub use bootstrap::DEFAULT_DIRECT_ROOM_NAME;

use conflua_domain::models::{
    Channel, ChannelStatus, HostingMode, Member, MemberGroup, MemberKind, Presence, Room, RoomKind,
    Session, WorkspaceKind,
};
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use crate::repo::parse_ts;

/// SQL-pushed filter criteria for listing channels in a room.
#[derive(Debug, Clone, Default)]
pub struct ChannelListFilter<'a> {
    pub status: Option<&'a str>,
    pub keyword: Option<&'a str>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

/// Paginated result returned by [`Storage::list_channels_filtered`].
#[derive(Debug, Clone)]
pub struct ChannelListPage {
    pub channels: Vec<Channel>,
    pub total: usize,
}

/// Result counts returned by [`Storage::clear_channel_atomic`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearChannelResult {
    pub removed_messages: u64,
    pub removed_deliveries: u64,
    pub removed_context_queries: u64,
    pub removed_members: u64,
    pub clear_event_id: i64,
}

pub(super) fn room_from_sqlite(row: &SqliteRow) -> Room {
    let kind_raw: String = row.get("room_kind");
    Room {
        id: row.get("id"),
        name: row.get("name"),
        workspace_path: row.get("workspace_path"),
        raw_workspace_path: row.get("raw_workspace_path"),
        description: row.get("description"),
        created_at: row
            .get::<Option<String>, _>("created_at")
            .map(|s| parse_ts(&s)),
        archived_at: row
            .get::<Option<String>, _>("deleted_at")
            .map(|s| parse_ts(&s)),
        repository_key: None,
        room_kind: RoomKind::parse(&kind_raw).unwrap_or(RoomKind::Project),
    }
}

pub(super) fn room_from_pg(row: &PgRow) -> Room {
    let kind_raw: String = row.get("room_kind");
    Room {
        id: row.get("id"),
        name: row.get("name"),
        workspace_path: row.get("workspace_path"),
        raw_workspace_path: row.get("raw_workspace_path"),
        description: row.get("description"),
        created_at: row.get("created_at"),
        archived_at: row.get("deleted_at"),
        repository_key: None,
        room_kind: RoomKind::parse(&kind_raw).unwrap_or(RoomKind::Project),
    }
}

pub(super) fn channel_from_sqlite(row: &SqliteRow) -> Channel {
    let status_raw: String = row.get("status");
    let kind_raw: String = row.get("workspace_kind");
    Channel {
        id: row.get("id"),
        room_id: row.get("room_id"),
        name: row.get("name"),
        description: row.get("description"),
        working_path: row
            .get::<Option<String>, _>("worktree_path")
            .unwrap_or_default(),
        is_default: row.get::<i64, _>("is_default") != 0,
        status: ChannelStatus::parse(&status_raw).unwrap_or(ChannelStatus::Active),
        workspace_kind: WorkspaceKind::parse(&kind_raw).unwrap_or(WorkspaceKind::Existing),
        branch: row.get("branch"),
        base_branch: row.get("base_branch"),
        base_commit: row.get("base_commit"),
        created_at: row
            .get::<Option<String>, _>("created_at")
            .map(|s| parse_ts(&s)),
        archived_at: row
            .get::<Option<String>, _>("archived_at")
            .map(|s| parse_ts(&s)),
    }
}

pub(super) fn channel_from_pg(row: &PgRow) -> Channel {
    let status_raw: String = row.get("status");
    let kind_raw: String = row.get("workspace_kind");
    Channel {
        id: row.get("id"),
        room_id: row.get("room_id"),
        name: row.get("name"),
        description: row.get("description"),
        working_path: row
            .get::<Option<String>, _>("worktree_path")
            .unwrap_or_default(),
        is_default: row.get("is_default"),
        status: ChannelStatus::parse(&status_raw).unwrap_or(ChannelStatus::Active),
        workspace_kind: WorkspaceKind::parse(&kind_raw).unwrap_or(WorkspaceKind::Existing),
        branch: row.get("branch"),
        base_branch: row.get("base_branch"),
        base_commit: row.get("base_commit"),
        created_at: row.get("created_at"),
        archived_at: row.get("archived_at"),
    }
}

pub(super) fn session_from_sqlite(row: &SqliteRow) -> Session {
    let runtime: String = row.get("runtime");
    let presence_raw: String = row.get("presence");
    Session {
        id: row.get("id"),
        name: row.get("name"),
        provider: row.get("provider"),
        can_rename: runtime == "codex",
        runtime,
        model: row.get("model"),
        reasoning_effort: row.get("reasoning_effort"),
        presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
        observed_at: row
            .get::<Option<String>, _>("observed_at")
            .map(|s| parse_ts(&s)),
    }
}

pub(super) fn session_from_pg(row: &PgRow) -> Session {
    let runtime: String = row.get("runtime");
    let presence_raw: String = row.get("presence");
    Session {
        id: row.get("id"),
        name: row.get("name"),
        provider: row.get("provider"),
        can_rename: runtime == "codex",
        runtime,
        model: row.get("model"),
        reasoning_effort: row.get("reasoning_effort"),
        presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
        observed_at: row.get("observed_at"),
    }
}

pub(super) fn group_from_sqlite(row: &SqliteRow) -> MemberGroup {
    MemberGroup {
        id: row.get("id"),
        room_id: row.get("room_id"),
        channel_id: row.get("channel_id"),
        name: row.get("name"),
        parent_group_id: row.get("parent_group_id"),
        deleted_at: row
            .get::<Option<String>, _>("deleted_at")
            .map(|s| parse_ts(&s)),
    }
}

pub(super) fn group_from_pg(row: &PgRow) -> MemberGroup {
    MemberGroup {
        id: row.get("id"),
        room_id: row.get("room_id"),
        channel_id: row.get("channel_id"),
        name: row.get("name"),
        parent_group_id: row.get("parent_group_id"),
        deleted_at: row.get("deleted_at"),
    }
}

pub(super) fn member_from_sqlite(row: &SqliteRow) -> Member {
    let kind_raw: String = row.get("kind");
    let presence_raw: String = row.get("presence");
    let hosting_raw: String = row.get("hosting_mode");
    Member {
        id: row.get("id"),
        kind: MemberKind::parse(&kind_raw).unwrap_or(MemberKind::Agent),
        session_id: row.get("session_id"),
        group_id: row.get("group_id"),
        name: row.get("name"),
        initials: row.get("initials"),
        presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
        activity: row.get("activity"),
        activity_source: row.get("activity_source"),
        observed_at: row
            .get::<Option<String>, _>("observed_at")
            .map(|s| parse_ts(&s)),
        deleted_at: row
            .get::<Option<String>, _>("deleted_at")
            .map(|s| parse_ts(&s)),
        hosting_mode: HostingMode::parse(&hosting_raw).unwrap_or(HostingMode::Managed),
        last_external_seen_at: row
            .get::<Option<String>, _>("last_external_seen_at")
            .map(|s| parse_ts(&s)),
    }
}

pub(super) fn member_from_pg(row: &PgRow) -> Member {
    let kind_raw: String = row.get("kind");
    let presence_raw: String = row.get("presence");
    let hosting_raw: String = row.get("hosting_mode");
    Member {
        id: row.get("id"),
        kind: MemberKind::parse(&kind_raw).unwrap_or(MemberKind::Agent),
        session_id: row.get("session_id"),
        group_id: row.get("group_id"),
        name: row.get("name"),
        initials: row.get("initials"),
        presence: Presence::parse(&presence_raw).unwrap_or(Presence::Unknown),
        activity: row.get("activity"),
        activity_source: row.get("activity_source"),
        observed_at: row.get("observed_at"),
        deleted_at: row.get("deleted_at"),
        hosting_mode: HostingMode::parse(&hosting_raw).unwrap_or(HostingMode::Managed),
        last_external_seen_at: row.get("last_external_seen_at"),
    }
}

pub(super) fn workspace_path_identity(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed
    }
}

pub(super) fn offline_session_activity(runtime: Option<&str>) -> (&'static str, &'static str) {
    match runtime.map(str::trim) {
        Some("antigravity") => (
            "antigravity",
            "Antigravity 会话离线，当前未建立托管连接；可恢复会话或发送消息自动接管",
        ),
        Some("grok") => (
            "grok",
            "Grok Build 会话离线；可恢复会话或发送消息建立托管连接",
        ),
        Some("claude") => (
            "claude",
            "Claude Code 会话离线；可恢复会话或发送消息建立托管连接",
        ),
        _ => ("codex", "共享 Codex 会话离线"),
    }
}
