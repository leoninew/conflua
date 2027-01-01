mod codex_confirm;
mod context_inbox;
mod deliveries;
mod filter;
pub(in crate::repo) mod helpers;
mod publish;
mod queries;
mod queue;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    CapabilityReference, Delivery, DeliveryMode, DeliveryStatus, HostingMode, Message,
};

/// Exact interruption error text aligned with Python `INTERRUPTED_SUBMISSION.error`.
pub const INTERRUPTED_SUBMISSION_ERROR: &str = "提交中断，发送结果未知；不会自动重发";

/// Default note text for queued Codex deliveries aligned with Python `QUEUED_NOTE`.
pub const QUEUED_NOTE: &str = "已入队，等待原会话消费；如已中断，请在原 Codex 会话继续";

/// Candidate queued Codex delivery eligible for one-time external queue activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedActivationCandidate {
    pub room_id: String,
    pub channel_id: String,
    pub delivery_id: String,
    pub target_session_id: String,
    pub queued_submission_id: String,
    pub client_message_id: String,
}

/// Message window query result with bidirectional pagination flags.
#[derive(Debug, Clone)]
pub struct MessageWindowPage {
    pub messages: Vec<Message>,
    pub has_more: bool,
    pub has_newer: bool,
}

/// Paginated active delivery queue result aligned with `application/rooms/queries.py::queue`.
#[derive(Debug, Clone)]
pub struct QueueMessagePage {
    pub messages: Vec<Message>,
    pub total_messages: i64,
    pub has_more: bool,
    pub next_before_seq: Option<i64>,
}

/// Result of looking up a publication record including soft-deleted rows.
#[derive(Debug, Clone)]
pub enum PublicationRecord {
    Active(Box<Message>),
    Cleared,
}

/// Result of an atomic channel-locked message publication.
#[derive(Debug, Clone)]
pub enum PublishOutcome {
    Created(Message),
    Existing(Message),
}

fn capability_key(cap: &CapabilityReference) -> (&'static str, &str) {
    match cap {
        CapabilityReference::Skill { id, .. } => ("skill", id.as_str()),
        CapabilityReference::McpServer { id, .. } => ("mcp_server", id.as_str()),
    }
}

/// Validate that a replayed `publicationId` carries the exact same message payload.
///
/// Mirrors `src/conflua/domain/rooms/rules.py::validate_publication_replay`.
pub fn validate_publication_replay(
    existing: &Message,
    content: &str,
    mentioned_member_ids: &[String],
    mentioned_group_ids: &[String],
    reply_to_message_id: Option<&str>,
    capabilities: &[CapabilityReference],
) -> Result<(), DomainError> {
    let existing_members: HashSet<&str> = existing
        .mentioned_member_ids
        .iter()
        .map(String::as_str)
        .collect();
    let candidate_members: HashSet<&str> =
        mentioned_member_ids.iter().map(String::as_str).collect();
    let existing_groups: HashSet<&str> = existing
        .mentioned_group_ids
        .iter()
        .map(String::as_str)
        .collect();
    let candidate_groups: HashSet<&str> = mentioned_group_ids.iter().map(String::as_str).collect();
    let existing_caps: HashSet<(&str, &str)> =
        existing.capabilities.iter().map(capability_key).collect();
    let candidate_caps: HashSet<(&str, &str)> = capabilities.iter().map(capability_key).collect();

    if existing.content != content
        || existing_members != candidate_members
        || existing_groups != candidate_groups
        || existing.reply_to_message_id.as_deref() != reply_to_message_id
        || existing_caps != candidate_caps
    {
        return Err(DomainError::conflict(
            "publication_id_conflict",
            "发布编号已用于另一条消息",
        ));
    }
    Ok(())
}

/// Result of cancelling unfinished deliveries for a channel queue clear.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClearedQueueDeliveries {
    pub removed_messages: u64,
    pub cleared_deliveries: u64,
    pub codex_targets: Vec<(String, Option<String>)>,
}

/// Complete payload returned by an atomic delivery claim inside a channel transaction.
#[derive(Debug, Clone)]
pub struct ClaimedDeliveryRow {
    pub room_id: String,
    pub channel_id: String,
    pub message_id: String,
    pub message_seq: i64,
    pub message_content: String,
    pub capabilities: Vec<CapabilityReference>,
    pub reply_to_message_seq: Option<i64>,
    pub sender_id: String,
    pub sender_name: String,
    pub sender_channel_id: Option<String>,
    pub recipient_id: String,
    pub recipient_name: String,
    pub target_member_hosting_mode: HostingMode,
    pub workspace_path: String,
    pub session_runtime: Option<String>,
    pub delivery: Delivery,
}

/// Single pull-mode inbox delivery paired with its hydrated message.
#[derive(Debug, Clone)]
pub struct InboxItem {
    pub delivery_id: String,
    pub status: DeliveryStatus,
    pub delivery_mode: DeliveryMode,
    pub created_at: DateTime<Utc>,
    pub received_at: Option<DateTime<Utc>>,
    pub message: Message,
}

/// Paginated member inbox snapshot anchored to a channel `event_id`.
#[derive(Debug, Clone)]
pub struct MemberInboxPage {
    pub event_id: i64,
    pub items: Vec<InboxItem>,
    pub has_more: bool,
}

/// Result of idempotently acknowledging pull-mode inbox deliveries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AckMemberInboxResult {
    pub acked_count: usize,
    pub delivery_ids: Vec<String>,
    pub event_id: i64,
}

#[derive(Clone)]
pub(super) enum BindValue {
    Text(String),
    I64(i64),
}

#[derive(Clone)]
pub(super) enum PgBind {
    Text(String),
    I64(i64),
    Ts(DateTime<Utc>),
}
