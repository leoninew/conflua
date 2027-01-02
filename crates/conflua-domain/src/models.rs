use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain_error::DomainError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentRuntime {
    Codex,
    Antigravity,
    Grok,
    Claude,
}

impl AgentRuntime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::Grok => "grok",
            Self::Claude => "claude",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "codex" => Some(Self::Codex),
            "antigravity" => Some(Self::Antigravity),
            "grok" => Some(Self::Grok),
            "claude" => Some(Self::Claude),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelStatus {
    Active,
    Archived,
}

impl ChannelStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "active" => Some(Self::Active),
            "archived" => Some(Self::Archived),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceKind {
    Existing,
    Worktree,
}

impl WorkspaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Existing => "existing",
            Self::Worktree => "worktree",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "existing" => Some(Self::Existing),
            "worktree" => Some(Self::Worktree),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Presence {
    Available,
    Busy,
    Offline,
    Unknown,
}

impl Presence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Busy => "busy",
            Self::Offline => "offline",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "available" => Some(Self::Available),
            "busy" => Some(Self::Busy),
            "offline" => Some(Self::Offline),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberKind {
    Human,
    Agent,
}

impl MemberKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "human" => Some(Self::Human),
            "agent" => Some(Self::Agent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostingMode {
    #[default]
    Managed,
    External,
}

impl HostingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Managed => "managed",
            Self::External => "external",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "managed" => Some(Self::Managed),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryMode {
    #[default]
    Push,
    Pull,
}

impl DeliveryMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Push => "push",
            Self::Pull => "pull",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "push" => Some(Self::Push),
            "pull" => Some(Self::Pull),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryStatus {
    Pending,
    Submitting,
    Queued,
    Received,
    Rejected,
    Unknown,
}

impl DeliveryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Submitting => "submitting",
            Self::Queued => "queued",
            Self::Received => "received",
            Self::Rejected => "rejected",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pending" => Some(Self::Pending),
            "submitting" => Some(Self::Submitting),
            "queued" => Some(Self::Queued),
            "received" => Some(Self::Received),
            "rejected" => Some(Self::Rejected),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Submitting | Self::Queued)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubmissionMethod {
    Queue,
    Steer,
    Prompt,
}

impl SubmissionMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Steer => "steer",
            Self::Prompt => "prompt",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "queue" => Some(Self::Queue),
            "steer" => Some(Self::Steer),
            "prompt" => Some(Self::Prompt),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Todo,
    InProgress,
    Blocked,
    Done,
    Cancelled,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Blocked => "blocked",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "todo" => Some(Self::Todo),
            "in_progress" => Some(Self::InProgress),
            "blocked" => Some(Self::Blocked),
            "done" => Some(Self::Done),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub fn is_closed(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CapabilityReference {
    Skill { id: String, name: String },
    McpServer { id: String, name: String },
}

impl CapabilityReference {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Skill { .. } => "skill",
            Self::McpServer { .. } => "mcp_server",
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::Skill { id, .. } | Self::McpServer { id, .. } => id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Skill { name, .. } | Self::McpServer { name, .. } => name,
        }
    }
}

/// Validate canonical lowercase hyphenated UUID (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`),
/// matching Python `canonical_session_id` (`422 session_id_invalid`).
pub fn canonical_session_id(raw: &str) -> Result<String, DomainError> {
    let bytes = raw.as_bytes();
    let valid = bytes.len() == 36
        && bytes[8] == b'-'
        && bytes[13] == b'-'
        && bytes[18] == b'-'
        && bytes[23] == b'-'
        && bytes.iter().enumerate().all(|(idx, b)| {
            if matches!(idx, 8 | 13 | 18 | 23) {
                *b == b'-'
            } else {
                matches!(b, b'0'..=b'9' | b'a'..=b'f')
            }
        });
    if !valid {
        return Err(DomainError::invalid_input(
            "session_id_invalid",
            "会话 ID 格式无效",
        ));
    }
    Ok(raw.to_string())
}

/// Normalize blank/empty optional text fields to `None` (matching Python `normalize_blank_text`).
pub fn normalize_blank_text(raw: Option<String>) -> Option<String> {
    raw.filter(|s| !s.trim().is_empty())
}

/// Deduplicate string IDs while preserving first-seen order.
pub fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

/// Validate a `ReferenceId` (`1..=128` chars, no NUL byte), returning `422 validation_error`.
pub fn validate_reference_id(raw: &str) -> Result<String, DomainError> {
    if raw.is_empty() || raw.chars().count() > 128 || raw.contains('\0') {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    Ok(raw.to_string())
}

/// Validate and deduplicate message `capabilities` (`<= 100`, valid capability ID,
/// trimmed non-empty `name` `1..=256` without NUL, dedup by `(type, id)`).
pub fn validate_and_normalize_capabilities(
    caps: Vec<CapabilityReference>,
) -> Result<Vec<CapabilityReference>, DomainError> {
    if caps.len() > 100 {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    let mut seen = HashSet::with_capacity(caps.len());
    let mut out = Vec::with_capacity(caps.len());
    for cap in caps {
        let (kind, raw_id, raw_name) = match cap {
            CapabilityReference::Skill { id, name } => ("skill", id, name),
            CapabilityReference::McpServer { id, name } => ("mcp_server", id, name),
        };
        if raw_name.contains('\0') || !crate::markdown::is_valid_capability_id(&raw_id) {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        let name = raw_name.trim().to_string();
        if name.is_empty() || name.chars().count() > 256 {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        if seen.insert((kind, raw_id.clone())) {
            let normalized = if kind == "skill" {
                CapabilityReference::Skill { id: raw_id, name }
            } else {
                CapabilityReference::McpServer { id: raw_id, name }
            };
            out.push(normalized);
        }
    }
    Ok(out)
}

/// Validate member group tree structural integrity (no duplicate IDs, no dangling parent,
/// no cycles, and no active member pointing to a missing group).
/// Mirrors Python `validate_member_tree` (`409 member_tree_corrupt`).
pub fn validate_member_tree(groups: &[MemberGroup], members: &[Member]) -> Result<(), DomainError> {
    let mut group_parents: std::collections::HashMap<&str, Option<&str>> =
        std::collections::HashMap::with_capacity(groups.len());
    for g in groups {
        if g.deleted_at.is_some() {
            continue;
        }
        if group_parents
            .insert(g.id.as_str(), g.parent_group_id.as_deref())
            .is_some()
        {
            return Err(DomainError::conflict(
                "member_tree_corrupt",
                "成员分组树数据损坏",
            ));
        }
    }
    for (&gid, &parent) in &group_parents {
        let mut cursor = parent;
        let mut visited = HashSet::new();
        visited.insert(gid);
        while let Some(pid) = cursor {
            if !visited.insert(pid) {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员分组树存在循环引用",
                ));
            }
            let Some(&next_parent) = group_parents.get(pid) else {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员分组树存在悬空父分组",
                ));
            };
            cursor = next_parent;
        }
    }
    for m in members {
        if m.deleted_at.is_some() {
            continue;
        }
        if let Some(gid) = m.group_id.as_deref() {
            if !group_parents.contains_key(gid) {
                return Err(DomainError::conflict(
                    "member_tree_corrupt",
                    "成员指向不存在的分组",
                ));
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageGroupMention {
    pub group_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoomKind {
    #[default]
    Project,
    Direct,
}

impl RoomKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Direct => "direct",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "project" => Some(Self::Project),
            "direct" => Some(Self::Direct),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub id: String,
    pub name: String,
    pub workspace_path: String,
    pub raw_workspace_path: String,
    pub description: String,
    pub created_at: Option<DateTime<Utc>>,
    pub archived_at: Option<DateTime<Utc>>,
    pub repository_key: Option<String>,
    #[serde(default)]
    pub room_kind: RoomKind,
}

impl Room {
    pub fn is_direct(&self) -> bool {
        self.room_kind == RoomKind::Direct
    }

    pub fn is_system(&self) -> bool {
        self.is_direct()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub room_id: String,
    pub name: String,
    pub description: String,
    pub working_path: String,
    pub is_default: bool,
    pub status: ChannelStatus,
    pub workspace_kind: WorkspaceKind,
    pub branch: Option<String>,
    pub base_branch: Option<String>,
    pub base_commit: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    pub archived_at: Option<DateTime<Utc>>,
}

impl Channel {
    pub fn validate_editable(&self) -> Result<(), DomainError> {
        if self.is_default {
            return Err(DomainError::conflict(
                "default_channel_read_only",
                "默认频道不能编辑",
            ));
        }
        Ok(())
    }

    pub fn require_active(&self) -> Result<(), DomainError> {
        if self.status == ChannelStatus::Archived {
            return Err(DomainError::conflict(
                "channel_archived",
                "频道已归档，当前为只读",
            ));
        }
        Ok(())
    }

    pub fn validate_deletable(&self) -> Result<(), DomainError> {
        if self.is_default {
            return Err(DomainError::conflict(
                "default_channel_required",
                "默认频道不能单独删除",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberGroup {
    pub id: String,
    pub room_id: String,
    pub channel_id: String,
    pub name: String,
    pub parent_group_id: Option<String>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub runtime: String,
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    pub presence: Presence,
    pub observed_at: Option<DateTime<Utc>>,
    pub can_rename: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub kind: MemberKind,
    pub session_id: Option<String>,
    pub group_id: Option<String>,
    pub name: String,
    pub initials: String,
    pub presence: Presence,
    pub activity: String,
    pub activity_source: String,
    pub observed_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub hosting_mode: HostingMode,
    #[serde(default)]
    pub last_external_seen_at: Option<DateTime<Utc>>,
}

impl Member {
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.kind == MemberKind::Human && self.session_id.is_some() {
            return Err(DomainError::invalid_input(
                "human_member_bind_forbidden",
                "Human members cannot bind a session",
            ));
        }
        if self.kind == MemberKind::Human && self.hosting_mode == HostingMode::External {
            return Err(DomainError::invalid_input(
                "human_member_hosting_mode_forbidden",
                "Human members cannot use external hosting mode",
            ));
        }
        if self.name.trim().is_empty() || self.name.contains('\0') {
            return Err(DomainError::invalid_input(
                "member_name_invalid",
                "成员名称不能为空",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub id: String,
    pub target_member_id: String,
    pub target_session_id: String,
    pub client_message_id: String,
    pub status: DeliveryStatus,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
    pub queued_at: Option<DateTime<Utc>>,
    pub received_at: Option<DateTime<Utc>>,
    pub received_item_id: Option<String>,
    pub received_turn_id: Option<String>,
    pub activation_attempted_at: Option<DateTime<Utc>>,
    pub note: Option<String>,
    pub queued_submission_id: Option<String>,
    pub receipt: Option<Value>,
    pub error: Option<String>,
    pub submission_method: Option<SubmissionMethod>,
    pub steered_turn_id: Option<String>,
    #[serde(default)]
    pub delivery_mode: DeliveryMode,
}

impl Delivery {
    pub fn validate_submission(&self) -> Result<(), DomainError> {
        match self.submission_method {
            Some(SubmissionMethod::Steer) => {
                if self.queued_at.is_some()
                    || self.queued_submission_id.is_some()
                    || self.receipt.is_some()
                    || self.activation_attempted_at.is_some()
                {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Steered input cannot have queue receipt or activation facts",
                    ));
                }
                if self.status == DeliveryStatus::Queued
                    && self
                        .steered_turn_id
                        .as_deref()
                        .is_none_or(|s| s.trim().is_empty())
                {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Accepted steered input requires a turn identity",
                    ));
                }
                if self.status == DeliveryStatus::Received
                    && (self.received_at.is_none()
                        || self.received_item_id.as_deref().is_none_or(str::is_empty)
                        || self.received_turn_id.as_deref().is_none_or(str::is_empty))
                {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Received steered input requires history evidence",
                    ));
                }
            }
            Some(SubmissionMethod::Prompt) => {
                if self.queued_at.is_some()
                    || self.queued_submission_id.is_some()
                    || self.receipt.is_some()
                    || self.activation_attempted_at.is_some()
                    || self.steered_turn_id.is_some()
                {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Direct prompt input cannot have queue or steer facts",
                    ));
                }
                if self.status == DeliveryStatus::Queued {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Direct prompt input cannot be queued",
                    ));
                }
                if self.status == DeliveryStatus::Received
                    && (self.received_at.is_none()
                        || self.received_item_id.as_deref().is_none_or(str::is_empty)
                        || self.received_turn_id.as_deref().is_none_or(str::is_empty))
                {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Received direct prompt input requires confirmation identifiers",
                    ));
                }
            }
            _ => {
                if self.steered_turn_id.is_some() {
                    return Err(DomainError::invalid_input(
                        "delivery_invalid",
                        "Steer turn identity requires a steered submission",
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    #[default]
    Chat,
    SystemNotice,
}

impl MessageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::SystemNotice => "system_notice",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "chat" => Some(Self::Chat),
            "system_notice" => Some(Self::SystemNotice),
            _ => None,
        }
    }

    pub fn is_chat(&self) -> bool {
        matches!(self, Self::Chat)
    }
}

pub const MAX_PERSISTED_DIRECT_STEPS: usize = 40;
pub const MAX_PERSISTED_STEP_DETAIL_BYTES: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalPlanStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfluaMcpCategory {
    Message,
    Task,
    Member,
    Channel,
    Room,
    Context,
    Queue,
    Capability,
    Preferences,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConfluaMcpFieldValue {
    Bool(bool),
    Int(i64),
    String(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfluaMcpSummary {
    pub tool: String,
    pub category: ConfluaMcpCategory,
    pub action_key: String,
    #[serde(default)]
    pub fields: BTreeMap<String, ConfluaMcpFieldValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalPlanEntry {
    pub text: String,
    #[serde(default = "default_plan_status")]
    pub status: TerminalPlanStatus,
}

fn default_plan_status() -> TerminalPlanStatus {
    TerminalPlanStatus::Pending
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectStepKind {
    Reasoning,
    Command,
    FileChange,
    Mcp,
    Tool,
    WebSearch,
    Plan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectStepStatus {
    Running,
    Completed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectStepSummary {
    pub item_id: String,
    pub kind: DirectStepKind,
    pub title: String,
    pub status: DirectStepStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflua_summary: Option<ConfluaMcpSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plan_entries: Vec<TerminalPlanEntry>,
}

fn truncate_utf8_bytes(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Keep at most the latest [`MAX_PERSISTED_DIRECT_STEPS`] steps and bound each step's
/// `detail` field to [`MAX_PERSISTED_STEP_DETAIL_BYTES`] UTF-8 bytes for `messages.meta_json`.
pub fn compact_persisted_steps(steps: &[DirectStepSummary]) -> Vec<DirectStepSummary> {
    let start = steps.len().saturating_sub(MAX_PERSISTED_DIRECT_STEPS);
    steps[start..]
        .iter()
        .cloned()
        .map(|mut step| {
            step.detail = step.detail.and_then(|raw| {
                if raw.trim().is_empty() {
                    return None;
                }
                let clipped = truncate_utf8_bytes(&raw, MAX_PERSISTED_STEP_DETAIL_BYTES);
                (!clipped.is_empty()).then(|| clipped.to_string())
            });
            step
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectMessageMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<DirectStepSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_runtime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectChannelState {
    pub room_id: String,
    pub channel_id: String,
    pub runtime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub publication_id: Option<String>,
    pub seq: i64,
    pub sender_id: String,
    pub sender_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_channel_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_channel_name: Option<String>,
    pub content: String,
    pub capabilities: Vec<CapabilityReference>,
    pub mentioned_member_ids: Vec<String>,
    pub mentioned_group_ids: Vec<String>,
    pub group_mentions: Vec<MessageGroupMention>,
    pub recipient_ids: Vec<String>,
    pub reply_to_message_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub deliveries: Vec<Delivery>,
    #[serde(default, skip_serializing_if = "MessageKind::is_chat")]
    pub message_kind: MessageKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_meta: Option<DirectMessageMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub room_id: String,
    pub channel_id: String,
    pub seq: i64,
    pub parent_task_id: Option<String>,
    pub depends_on_task_ids: Vec<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub assignee_member_id: Option<String>,
    pub created_by_member_id: Option<String>,
    pub note: Option<String>,
    pub source_message_seq: Option<i64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

impl Task {
    pub fn validate_fields(&self) -> Result<(), DomainError> {
        let title = self.title.trim();
        if title.is_empty() || title.chars().count() > 200 || title.contains('\0') {
            return Err(DomainError::invalid_input(
                "validation_error",
                "任务标题长度需在 1..=200 且不含 NUL 字符",
            ));
        }
        if self.seq < 1 {
            return Err(DomainError::invalid_input(
                "validation_error",
                "任务序号必须大于 0",
            ));
        }
        if let Some(desc) = &self.description {
            if desc.chars().count() > 4000 || desc.contains('\0') {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "任务描述最多 4000 字符且不含 NUL 字符",
                ));
            }
        }
        if let Some(note) = &self.note {
            if note.chars().count() > 2000 || note.contains('\0') {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "任务备注最多 2000 字符且不含 NUL 字符",
                ));
            }
        }
        if let Some(src_seq) = self.source_message_seq {
            if src_seq < 1 {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "来源消息序号必须大于 0",
                ));
            }
        }
        if let Some(parent_id) = &self.parent_task_id {
            validate_reference_id(parent_id)?;
        }
        if let Some(assignee_id) = &self.assignee_member_id {
            validate_reference_id(assignee_id)?;
        }
        for dep_id in &self.depends_on_task_ids {
            validate_reference_id(dep_id)?;
        }
        Ok(())
    }

    /// Apply status timing transitions (`started_at` on entering `in_progress`,
    /// `finished_at` on entering closed states).
    pub fn apply_status_timing(&mut self, next: TaskStatus, at: DateTime<Utc>) {
        if next == TaskStatus::InProgress && self.started_at.is_none() {
            self.started_at = Some(at);
        }
        if next.is_closed() {
            if self.finished_at.is_none() {
                self.finished_at = Some(at);
            }
        } else if self.status.is_closed() {
            self.finished_at = None;
        }
        self.status = next;
        self.updated_at = at;
    }
}

/// Validate parent chain and dependency DAG acyclicity (matching `domain/rooms/tasks.py`).
pub fn validate_task_graph(existing: &[Task], candidate: &Task) -> Result<(), DomainError> {
    candidate.validate_fields()?;

    let mut by_id: HashMap<&str, &Task> = existing.iter().map(|t| (t.id.as_str(), t)).collect();
    by_id.insert(candidate.id.as_str(), candidate);

    // 1. Parent chain cycle & existence check
    let mut visited = HashSet::new();
    visited.insert(candidate.id.as_str());
    let mut parent_id = candidate.parent_task_id.as_deref();
    while let Some(pid) = parent_id {
        if !visited.insert(pid) {
            return Err(DomainError::conflict(
                "task_parent_cycle",
                "任务父子关系存在循环",
            ));
        }
        let Some(parent) = by_id.get(pid) else {
            return Err(DomainError::not_found(
                "task_parent_not_found",
                "父任务不存在",
            ));
        };
        parent_id = parent.parent_task_id.as_deref();
    }

    // 2. Dependency existence check
    for dep in &candidate.depends_on_task_ids {
        if dep == &candidate.id {
            return Err(DomainError::conflict(
                "task_dependency_cycle",
                "任务依赖关系存在循环",
            ));
        }
        if !by_id.contains_key(dep.as_str()) {
            return Err(DomainError::not_found(
                "task_dependency_not_found",
                "前置任务不存在",
            ));
        }
    }

    // 3. Kahn's topological sort for full DAG cycle detection
    let mut in_degree: HashMap<&str, usize> = by_id.keys().map(|&k| (k, 0)).collect();
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();
    for (&tid, task) in &by_id {
        for dep in &task.depends_on_task_ids {
            dependents.entry(dep.as_str()).or_default().push(tid);
            if let Some(deg) = in_degree.get_mut(tid) {
                *deg += 1;
            }
        }
    }

    let mut queue: VecDeque<&str> = in_degree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(&k, _)| k)
        .collect();
    let mut processed = 0usize;
    while let Some(node) = queue.pop_front() {
        processed += 1;
        if let Some(children) = dependents.get(node) {
            for &child in children {
                if let Some(deg) = in_degree.get_mut(child) {
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(child);
                    }
                }
            }
        }
    }

    if processed != by_id.len() {
        return Err(DomainError::conflict(
            "task_dependency_cycle",
            "任务依赖关系存在循环",
        ));
    }

    Ok(())
}

/// Validate that setting `parent_id` for `moving_id` creates no group hierarchy cycle.
pub fn validate_group_parent(
    groups: &HashMap<String, MemberGroup>,
    parent_id: Option<&str>,
    moving_id: Option<&str>,
) -> Result<(), DomainError> {
    let Some(mut current) = parent_id else {
        return Ok(());
    };
    if !groups.contains_key(current) {
        return Err(DomainError::not_found(
            "member_group_not_found",
            "成员分组不存在",
        ));
    }
    let mut visited = HashSet::new();
    loop {
        if moving_id == Some(current) {
            return Err(DomainError::conflict(
                "member_group_cycle",
                "分组不能移入自身或下级",
            ));
        }
        if !visited.insert(current) {
            return Err(DomainError::conflict(
                "member_tree_corrupt",
                "成员分组树已损坏",
            ));
        }
        let Some(group) = groups.get(current) else {
            return Err(DomainError::conflict(
                "member_tree_corrupt",
                "成员分组树已损坏",
            ));
        };
        match group.parent_group_id.as_deref() {
            Some(next) => current = next,
            None => break,
        }
    }
    Ok(())
}

/// Expand root group IDs to include every descendant group ID.
pub fn expand_group_subtrees(
    groups: &HashMap<String, MemberGroup>,
    roots: &[String],
) -> HashSet<String> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for g in groups.values() {
        if let Some(pid) = g.parent_group_id.as_deref() {
            children.entry(pid).or_default().push(g.id.as_str());
        }
    }
    let mut expanded = HashSet::new();
    let mut stack: Vec<&str> = roots.iter().map(String::as_str).collect();
    while let Some(gid) = stack.pop() {
        if expanded.insert(gid.to_string()) {
            if let Some(kids) = children.get(gid) {
                stack.extend(kids.iter().copied());
            }
        }
    }
    expanded
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomEvent {
    pub event_id: i64,
    pub room_id: String,
    pub channel_id: String,
    pub kind: String,
    pub entity_id: String,
    pub message_id: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberContextQuery {
    pub id: String,
    pub room_id: String,
    pub channel_id: String,
    pub member_id: String,
    pub message_id: Option<String>,
    pub keyword: Option<String>,
    pub before_seq: Option<i64>,
    pub after_seq: Option<i64>,
    pub page_limit: i64,
    pub provided_at: DateTime<Utc>,
    pub message_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredImage {
    pub id: String,
    pub path: String,
    pub media_type: String,
    pub size_bytes: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_task(id: &str, seq: i64, parent: Option<&str>, deps: &[&str]) -> Task {
        let now = Utc::now();
        Task {
            id: id.into(),
            room_id: "r1".into(),
            channel_id: "c1".into(),
            seq,
            parent_task_id: parent.map(ToOwned::to_owned),
            depends_on_task_ids: deps.iter().map(|s| s.to_string()).collect(),
            title: format!("Task {id}"),
            description: None,
            status: TaskStatus::Todo,
            assignee_member_id: None,
            created_by_member_id: None,
            note: None,
            source_message_seq: None,
            created_at: now,
            updated_at: now,
            started_at: None,
            finished_at: None,
        }
    }

    #[test]
    fn task_dag_detects_direct_and_indirect_cycles() {
        let a = sample_task("a", 1, None, &[]);
        let b = sample_task("b", 2, None, &["a"]);
        let c = sample_task("c", 3, None, &["b"]);

        // Valid chain
        assert!(validate_task_graph(&[a.clone(), b.clone()], &c).is_ok());

        // Self-dependency cycle
        let self_dep = sample_task("a", 1, None, &["a"]);
        assert_eq!(
            validate_task_graph(&[], &self_dep).unwrap_err().code,
            "task_dependency_cycle"
        );

        // Indirect cycle: a depends on c -> b -> a
        let a_cyc = sample_task("a", 1, None, &["c"]);
        assert_eq!(
            validate_task_graph(&[a.clone(), b.clone(), c.clone()], &a_cyc)
                .unwrap_err()
                .code,
            "task_dependency_cycle"
        );

        // Parent cycle
        let p_a = sample_task("a", 1, Some("b"), &[]);
        assert_eq!(
            validate_task_graph(&[a.clone(), sample_task("b", 2, Some("a"), &[])], &p_a)
                .unwrap_err()
                .code,
            "task_parent_cycle"
        );

        // Missing dependency
        let missing = sample_task("d", 4, None, &["nope"]);
        assert_eq!(
            validate_task_graph(&[a], &missing).unwrap_err().code,
            "task_dependency_not_found"
        );
    }

    #[test]
    fn delivery_submission_validation_enforces_steer_and_prompt_invariants() {
        let mut d = Delivery {
            id: "d1".into(),
            target_member_id: "m1".into(),
            target_session_id: "s1".into(),
            client_message_id: "cm1".into(),
            status: DeliveryStatus::Queued,
            updated_at: Utc::now(),
            deleted_at: None,
            queued_at: None,
            received_at: None,
            received_item_id: None,
            received_turn_id: None,
            activation_attempted_at: None,
            note: None,
            queued_submission_id: None,
            receipt: None,
            error: None,
            submission_method: Some(SubmissionMethod::Prompt),
            steered_turn_id: None,
            delivery_mode: DeliveryMode::Push,
        };
        assert!(d.validate_submission().is_err()); // prompt cannot be queued
        d.submission_method = Some(SubmissionMethod::Steer);
        assert!(d.validate_submission().is_err()); // steer queued requires turn id
        d.steered_turn_id = Some("turn-1".into());
        assert!(d.validate_submission().is_ok());
    }

    #[test]
    fn hosting_and_delivery_modes_roundtrip_and_default_safely() {
        assert_eq!(HostingMode::default(), HostingMode::Managed);
        assert_eq!(HostingMode::parse("managed"), Some(HostingMode::Managed));
        assert_eq!(HostingMode::parse("external"), Some(HostingMode::External));
        assert_eq!(HostingMode::parse("unknown"), None);
        assert_eq!(DeliveryMode::default(), DeliveryMode::Push);
        assert_eq!(DeliveryMode::parse("push"), Some(DeliveryMode::Push));
        assert_eq!(DeliveryMode::parse("pull"), Some(DeliveryMode::Pull));
        assert_eq!(DeliveryMode::parse("other"), None);

        let raw_member = serde_json::json!({
            "id": "m1",
            "kind": "agent",
            "sessionId": "0194f1c1-1111-7000-8000-000000000001",
            "groupId": null,
            "name": "Lead",
            "initials": "LE",
            "presence": "available",
            "activity": "",
            "activitySource": "antigravity",
            "observedAt": null,
            "deletedAt": null
        });
        let member: Member = serde_json::from_value(raw_member).unwrap();
        assert_eq!(member.hosting_mode, HostingMode::Managed);
        assert!(member.last_external_seen_at.is_none());

        let mut human = member.clone();
        human.kind = MemberKind::Human;
        human.session_id = None;
        human.hosting_mode = HostingMode::External;
        assert_eq!(
            human.validate().unwrap_err().code,
            "human_member_hosting_mode_forbidden"
        );
    }

    #[test]
    fn room_kind_roundtrips_and_defaults_to_project() {
        assert_eq!(RoomKind::default(), RoomKind::Project);
        assert_eq!(RoomKind::parse("project"), Some(RoomKind::Project));
        assert_eq!(RoomKind::parse("direct"), Some(RoomKind::Direct));
        assert_eq!(RoomKind::parse("other"), None);
        assert_eq!(RoomKind::Project.as_str(), "project");
        assert_eq!(RoomKind::Direct.as_str(), "direct");

        let legacy_json = serde_json::json!({
            "id": "r1",
            "name": "Legacy",
            "workspacePath": "/tmp/legacy",
            "rawWorkspacePath": "/tmp/legacy",
            "description": "",
            "createdAt": null,
            "archivedAt": null,
            "repositoryKey": null
        });
        let legacy_room: Room = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(legacy_room.room_kind, RoomKind::Project);
        assert!(!legacy_room.is_direct());
        assert!(!legacy_room.is_system());

        let mut direct_room = legacy_room.clone();
        direct_room.room_kind = RoomKind::Direct;
        assert!(direct_room.is_direct());
        assert!(direct_room.is_system());
        let encoded = serde_json::to_value(&direct_room).unwrap();
        assert_eq!(encoded["roomKind"], "direct");
        let decoded: Room = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded.room_kind, RoomKind::Direct);
    }

    #[test]
    fn message_kind_and_direct_meta_default_cleanly_and_roundtrip() {
        assert_eq!(MessageKind::default(), MessageKind::Chat);
        assert_eq!(MessageKind::parse("chat"), Some(MessageKind::Chat));
        assert_eq!(
            MessageKind::parse("system_notice"),
            Some(MessageKind::SystemNotice)
        );
        assert_eq!(MessageKind::parse("unknown"), None);
        assert_eq!(MessageKind::Chat.as_str(), "chat");
        assert_eq!(MessageKind::SystemNotice.as_str(), "system_notice");

        let legacy_json = serde_json::json!({
            "id": "m1",
            "publicationId": null,
            "seq": 1,
            "senderId": "u1",
            "senderName": "用户",
            "content": "hi",
            "capabilities": [],
            "mentionedMemberIds": [],
            "mentionedGroupIds": [],
            "groupMentions": [],
            "recipientIds": [],
            "replyToMessageId": null,
            "createdAt": "2027-01-02T00:00:00Z",
            "deliveries": []
        });
        let chat_msg: Message = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(chat_msg.message_kind, MessageKind::Chat);
        assert!(chat_msg.direct_meta.is_none());
        let chat_encoded = serde_json::to_value(&chat_msg).unwrap();
        assert!(chat_encoded.get("messageKind").is_none());
        assert!(chat_encoded.get("directMeta").is_none());

        let mut notice = chat_msg;
        notice.message_kind = MessageKind::SystemNotice;
        notice.direct_meta = Some(DirectMessageMeta {
            runtime: Some("claude".into()),
            model: Some("claude-sonnet-4".into()),
            reasoning_effort: Some("high".into()),
            turn_id: None,
            turn_status: None,
            notice_kind: Some("agent_switched".into()),
            previous_runtime: Some("codex".into()),
            previous_model: Some("gpt-5.4".into()),
            ..Default::default()
        });
        let notice_encoded = serde_json::to_value(&notice).unwrap();
        assert_eq!(notice_encoded["messageKind"], "system_notice");
        assert_eq!(notice_encoded["directMeta"]["noticeKind"], "agent_switched");
        assert_eq!(notice_encoded["directMeta"]["previousRuntime"], "codex");
        assert!(notice_encoded["directMeta"].get("steps").is_none());
        let notice_decoded: Message = serde_json::from_value(notice_encoded).unwrap();
        assert_eq!(notice_decoded, notice);
    }

    #[test]
    fn compact_persisted_steps_bounds_count_and_utf8_detail() {
        let long_utf8 = "中".repeat(900); // 2700 bytes
        let steps: Vec<DirectStepSummary> = (0..45)
            .map(|i| DirectStepSummary {
                item_id: format!("s-{i}"),
                kind: DirectStepKind::Command,
                title: format!("cmd {i}"),
                status: DirectStepStatus::Completed,
                detail: Some(long_utf8.clone()),
                error: None,
                duration_ms: Some(i as i64),
                exit_code: Some(0),
                conflua_summary: None,
                plan_entries: Vec::new(),
            })
            .collect();

        let compacted = compact_persisted_steps(&steps);
        assert_eq!(compacted.len(), MAX_PERSISTED_DIRECT_STEPS);
        assert_eq!(compacted[0].item_id, "s-5");
        assert_eq!(compacted[39].item_id, "s-44");
        let detail = compacted[0].detail.as_deref().unwrap();
        assert!(detail.len() <= MAX_PERSISTED_STEP_DETAIL_BYTES);
        assert!(detail.chars().all(|c| c == '中'));

        let meta = DirectMessageMeta {
            runtime: Some("codex".into()),
            turn_id: Some("turn-1".into()),
            duration_ms: Some(1234),
            steps: compacted,
            ..Default::default()
        };
        let encoded = serde_json::to_value(&meta).unwrap();
        assert_eq!(encoded["durationMs"], 1234);
        assert_eq!(encoded["steps"].as_array().unwrap().len(), 40);
        let decoded: DirectMessageMeta = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, meta);
    }
}
