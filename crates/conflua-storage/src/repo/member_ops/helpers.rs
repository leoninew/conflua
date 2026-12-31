use std::collections::{HashMap, HashSet};

use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{HostingMode, Member, MemberGroup, MemberKind, Presence};
use sqlx::{postgres::PgRow, sqlite::SqliteRow, Row};

use crate::repo::parse_ts;

/// Collect unique, ascending-sorted room IDs and `(room_id, channel_id)` targets so PostgreSQL
/// multi-channel transactions always acquire Level 1 (`rooms`) locks in ascending `room_id` order
/// followed by Level 2 (`channels`) locks in ascending `(room_id, channel_id)` order.
pub(super) fn collect_ordered_room_and_channel_locks(
    extra_rooms: impl IntoIterator<Item = String>,
    channel_targets: impl IntoIterator<Item = (String, String)>,
) -> (Vec<String>, Vec<(String, String)>) {
    let mut channels: Vec<(String, String)> = channel_targets.into_iter().collect();
    channels.sort();
    channels.dedup();
    let mut rooms: Vec<String> = extra_rooms.into_iter().collect();
    rooms.extend(channels.iter().map(|(r, _)| r.clone()));
    rooms.sort();
    rooms.dedup();
    (rooms, channels)
}

/// Normalize a workspace/working path into a canonical identity for equality comparison,
/// aligned with Python `normalize_workspace_identity`.
pub fn normalize_workspace_identity(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let bytes = trimmed.as_bytes();
    let is_windows_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';

    let (prefix, rest) = if is_windows_drive {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let after_colon = &trimmed[2..];
        let rest = after_colon.trim_start_matches('/');
        (format!("{drive}:/"), rest)
    } else if let Some(after_root) = trimmed.strip_prefix('/') {
        ("/".to_string(), after_root)
    } else {
        (String::new(), trimmed.as_str())
    };

    let mut stack: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                if !stack.is_empty() && stack.last() != Some(&"..") {
                    stack.pop();
                } else if prefix.is_empty() {
                    stack.push("..");
                }
            }
            other => stack.push(other),
        }
    }

    if is_windows_drive {
        let joined = stack.join("/").to_ascii_lowercase();
        format!("{prefix}{joined}")
    } else if prefix == "/" {
        if stack.is_empty() {
            "/".to_string()
        } else {
            format!("/{}", stack.join("/"))
        }
    } else {
        stack.join("/")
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

pub(super) fn validate_member_tree(
    groups: &HashMap<String, MemberGroup>,
    members: &[Member],
) -> Result<(), DomainError> {
    let mut checked: HashSet<&str> = HashSet::new();
    for gid in groups.keys() {
        let mut visited: HashSet<&str> = HashSet::new();
        let mut cur = Some(gid.as_str());
        while let Some(id) = cur {
            if checked.contains(id) {
                break;
            }
            if !visited.insert(id) {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员分组树已损坏",
                ));
            }
            let Some(group) = groups.get(id) else {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员分组树已损坏",
                ));
            };
            cur = group.parent_group_id.as_deref();
        }
        checked.extend(visited);
    }
    for member in members {
        if let Some(ref gid) = member.group_id {
            if member.kind == MemberKind::Human || !groups.contains_key(gid) {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员分组树已损坏",
                ));
            }
        }
    }
    Ok(())
}

/// Walk subtree rooted at `root_id` in parent-before-child order so reversing yields
/// child-before-parent deletion order (honoring parent FK constraints).
pub(super) fn walk_group_subtree_ordered(
    groups: &HashMap<String, MemberGroup>,
    root_id: &str,
) -> Vec<String> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for group in groups.values() {
        if let Some(pid) = group.parent_group_id.as_deref() {
            children.entry(pid).or_default().push(group.id.as_str());
        }
    }
    for kids in children.values_mut() {
        kids.sort_unstable();
    }
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![root_id];
    while let Some(gid) = stack.pop() {
        if seen.insert(gid) {
            order.push(gid.to_string());
            if let Some(kids) = children.get(gid) {
                for &kid in kids.iter().rev() {
                    stack.push(kid);
                }
            }
        }
    }
    order
}

pub(super) fn workspace_paths_match(left: &str, right: &str) -> bool {
    if normalize_workspace_identity(left) == normalize_workspace_identity(right) {
        return true;
    }
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub(super) fn validate_migration_target(
    source_status: &str,
    target_status: &str,
    source_working_path: &str,
    target_working_path: &str,
    source_member: &Member,
    target_members: &[Member],
    next_name: &str,
) -> Result<(), DomainError> {
    if source_status != "active" || target_status != "active" {
        return Err(DomainError::conflict(
            "channel_archived",
            "频道已归档，当前为只读",
        ));
    }
    if !workspace_paths_match(source_working_path, target_working_path) {
        return Err(DomainError::conflict(
            "channel_directory_mismatch",
            "目标频道工作目录与当前频道不一致，无法迁移",
        ));
    }
    if source_member.kind == MemberKind::Human {
        return Err(DomainError::invalid_input(
            "human_member_edit_forbidden",
            "不能编辑固定用户成员",
        ));
    }
    if target_members.iter().any(|m| m.name == next_name) {
        return Err(DomainError::conflict(
            "member_name_conflict",
            "目标频道中已有同名成员",
        ));
    }
    if let Some(ref sid) = source_member.session_id {
        if target_members.iter().any(|m| {
            m.session_id
                .as_deref()
                .is_some_and(|other| other.eq_ignore_ascii_case(sid))
        }) {
            return Err(DomainError::conflict(
                "member_session_conflict",
                "目标频道中已有绑定同一会话的成员",
            ));
        }
    }
    Ok(())
}
