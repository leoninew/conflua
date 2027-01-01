// Atomic member migration, recursive member group deletion, and session-binding helpers.

mod helpers;
mod lifecycle;
mod presence;
mod sessions;
#[cfg(test)]
mod tests;

pub use helpers::normalize_workspace_identity;

use conflua_domain::models::{HostingMode, Member, Presence, Session, WorkspaceKind};

/// Result of atomically migrating a member across two active same-directory channels in a room.
#[derive(Debug, Clone)]
pub struct MigratedMemberResult {
    pub migrated: Member,
    pub retired_member_id: String,
    pub source_channel_id: String,
    pub target_channel_id: String,
}

/// Result of atomically deleting a member group and its descendant subtree.
#[derive(Debug, Clone)]
pub struct DeletedGroupSubtree {
    pub deleted_group_ids: Vec<String>,
    pub removed_members: Vec<Member>,
}

/// Active global session binding across non-deleted rooms and active channels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSessionBinding {
    pub room_id: String,
    pub channel_id: String,
    pub member_id: String,
    pub member_name: String,
}

/// Single-SQL projection of an active agent session's membership in an active channel
/// within a room, ordered by channel display order (default first, then created_at ASC, id ASC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomAgentChannelBinding {
    pub session_id: String,
    pub channel_id: String,
    pub channel_name: String,
    pub is_default: bool,
    pub workspace_kind: WorkspaceKind,
}

/// Active member bound to a session within an active channel of a non-deleted room,
/// ordered by channel display order (default first, then `created_at ASC, id ASC`).
#[derive(Debug, Clone)]
pub struct RoomSessionMember {
    pub channel_id: String,
    pub channel_name: String,
    pub is_default: bool,
    pub member: Member,
}

/// Active bound agent member joined with its session runtime across non-deleted rooms
/// and active channels (single-query projection avoiding N+1 lookups).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBoundSessionRow {
    pub room_id: String,
    pub channel_id: String,
    pub member_id: String,
    pub session_id: String,
    pub runtime: String,
    pub current_presence: Presence,
    pub current_activity: String,
    pub hosting_mode: HostingMode,
}

/// Session record joined with its owning non-deleted room's workspace path.
#[derive(Debug, Clone)]
pub struct GlobalSessionRecord {
    pub room_id: String,
    pub workspace_path: String,
    pub session: Session,
}
