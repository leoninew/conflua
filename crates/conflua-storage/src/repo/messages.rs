use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    CapabilityReference, Delivery, DeliveryMode, DeliveryStatus, HostingMode, MemberContextQuery,
    Message, MessageGroupMention, RoomEvent, SubmissionMethod,
};
use serde_json::Value;
use sqlx::{postgres::PgRow, sqlite::SqliteRow, PgConnection, Row, SqliteConnection};

use super::locks::{begin_pg_write, begin_sqlite_write, lock_channel_pg, lock_channels_pg};
use super::{
    escape_like, format_ts, map_sqlx_error, parse_ts, MessageFilter, MessageSearchFilter, PoolRef,
    Storage,
};
use crate::pool::DbPool;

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

fn sqlite_placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

fn pg_placeholders(count: usize, next_param: &mut impl FnMut() -> String) -> String {
    (0..count)
        .map(|_| next_param())
        .collect::<Vec<_>>()
        .join(", ")
}

fn push_sqlite_search_filter(
    sf: &MessageSearchFilter,
    clauses: &mut Vec<String>,
    binds: &mut Vec<BindValue>,
) {
    if !sf.sender_ids.is_empty() {
        clauses.push(format!(
            "m.publisher_id IN ({})",
            sqlite_placeholders(sf.sender_ids.len())
        ));
        for id in &sf.sender_ids {
            binds.push(BindValue::Text(id.clone()));
        }
    }
    if !sf.exclude_sender_ids.is_empty() {
        clauses.push(format!(
            "m.publisher_id NOT IN ({})",
            sqlite_placeholders(sf.exclude_sender_ids.len())
        ));
        for id in &sf.exclude_sender_ids {
            binds.push(BindValue::Text(id.clone()));
        }
    }

    let mut positive_targets = Vec::new();
    if !sf.recipient_ids.is_empty() {
        positive_targets.push(format!(
            "EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id IN ({}))",
            sqlite_placeholders(sf.recipient_ids.len())
        ));
        for id in &sf.recipient_ids {
            binds.push(BindValue::Text(id.clone()));
        }
    }
    if !sf.group_ids.is_empty() || !sf.group_names.is_empty() {
        let mut gp = Vec::new();
        if !sf.group_ids.is_empty() {
            gp.push(format!(
                "mgm.group_id IN ({})",
                sqlite_placeholders(sf.group_ids.len())
            ));
            for gid in &sf.group_ids {
                binds.push(BindValue::Text(gid.clone()));
            }
        }
        if !sf.group_names.is_empty() {
            gp.push(format!(
                "LOWER(mgm.group_name) IN ({})",
                sqlite_placeholders(sf.group_names.len())
            ));
            for name in &sf.group_names {
                binds.push(BindValue::Text(name.to_lowercase()));
            }
        }
        positive_targets.push(format!(
            "EXISTS (SELECT 1 FROM message_group_mentions mgm WHERE mgm.room_id = m.room_id AND mgm.channel_id = m.channel_id AND mgm.message_id = m.id AND ({}))",
            gp.join(" OR ")
        ));
    }
    if !positive_targets.is_empty() {
        clauses.push(format!("({})", positive_targets.join(" OR ")));
    }

    if !sf.exclude_recipient_ids.is_empty() {
        clauses.push(format!(
            "NOT EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id IN ({}))",
            sqlite_placeholders(sf.exclude_recipient_ids.len())
        ));
        for id in &sf.exclude_recipient_ids {
            binds.push(BindValue::Text(id.clone()));
        }
    }
    if !sf.exclude_group_ids.is_empty() || !sf.exclude_group_names.is_empty() {
        let mut gp = Vec::new();
        if !sf.exclude_group_ids.is_empty() {
            gp.push(format!(
                "mgm.group_id IN ({})",
                sqlite_placeholders(sf.exclude_group_ids.len())
            ));
            for gid in &sf.exclude_group_ids {
                binds.push(BindValue::Text(gid.clone()));
            }
        }
        if !sf.exclude_group_names.is_empty() {
            gp.push(format!(
                "LOWER(mgm.group_name) IN ({})",
                sqlite_placeholders(sf.exclude_group_names.len())
            ));
            for name in &sf.exclude_group_names {
                binds.push(BindValue::Text(name.to_lowercase()));
            }
        }
        clauses.push(format!(
            "NOT EXISTS (SELECT 1 FROM message_group_mentions mgm WHERE mgm.room_id = m.room_id AND mgm.channel_id = m.channel_id AND mgm.message_id = m.id AND ({}))",
            gp.join(" OR ")
        ));
    }

    for term in &sf.terms {
        clauses.push("instr(LOWER(m.content), LOWER(?)) > 0".to_string());
        binds.push(BindValue::Text(term.clone()));
    }
    for term in &sf.exclude_terms {
        clauses.push("instr(LOWER(m.content), LOWER(?)) = 0".to_string());
        binds.push(BindValue::Text(term.clone()));
    }

    if let Some(after) = sf.created_after {
        clauses.push("julianday(m.created_at) >= julianday(?)".to_string());
        binds.push(BindValue::Text(format_ts(after)));
    }
    if let Some(before) = sf.created_before {
        clauses.push("julianday(m.created_at) < julianday(?)".to_string());
        binds.push(BindValue::Text(format_ts(before)));
    }
    if let Some(seq_min) = sf.seq_min {
        clauses.push("m.seq >= ?".to_string());
        binds.push(BindValue::I64(seq_min));
    }
    if let Some(seq_max) = sf.seq_max {
        clauses.push("m.seq <= ?".to_string());
        binds.push(BindValue::I64(seq_max));
    }
    if let Some(has_reply) = sf.has_reply {
        if has_reply {
            clauses.push("m.reply_to_message_id IS NOT NULL".to_string());
        } else {
            clauses.push("m.reply_to_message_id IS NULL".to_string());
        }
    }
    if let Some(has_code) = sf.has_code {
        if has_code {
            clauses.push("instr(m.content, '```') > 0".to_string());
        } else {
            clauses.push("instr(m.content, '```') = 0".to_string());
        }
    }
    if let Some(has_image) = sf.has_image {
        if has_image {
            clauses.push("(instr(m.content, '![') > 0 AND instr(m.content, '](') > 0)".to_string());
        } else {
            clauses.push(
                "NOT (instr(m.content, '![') > 0 AND instr(m.content, '](') > 0)".to_string(),
            );
        }
    }
}

fn push_sqlite_message_filter_clauses(
    filter: &MessageFilter,
    clauses: &mut Vec<String>,
    binds: &mut Vec<BindValue>,
) {
    if let Some(mid) = &filter.member_id {
        clauses.push(
            "(m.publisher_id = ? OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = ?))"
                .to_string(),
        );
        binds.push(BindValue::Text(mid.clone()));
        binds.push(BindValue::Text(mid.clone()));
    }
    if let Some(kw) = filter
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        clauses.push("instr(m.content, ?) > 0".to_string());
        binds.push(BindValue::Text(kw.to_string()));
    }
    if let Some(since) = filter.since {
        clauses.push("julianday(m.created_at) >= julianday(?)".to_string());
        binds.push(BindValue::Text(format_ts(since)));
    }
    if let Some(until) = filter.until {
        clauses.push("julianday(m.created_at) <= julianday(?)".to_string());
        binds.push(BindValue::Text(format_ts(until)));
    }
    if let Some(sf) = filter.search_filter.as_ref().filter(|f| !f.is_empty()) {
        push_sqlite_search_filter(sf, clauses, binds);
    }
}

fn push_pg_search_filter(
    sf: &MessageSearchFilter,
    clauses: &mut Vec<String>,
    binds: &mut Vec<PgBind>,
    next_param: &mut impl FnMut() -> String,
) {
    if !sf.sender_ids.is_empty() {
        clauses.push(format!(
            "m.publisher_id IN ({})",
            pg_placeholders(sf.sender_ids.len(), next_param)
        ));
        for id in &sf.sender_ids {
            binds.push(PgBind::Text(id.clone()));
        }
    }
    if !sf.exclude_sender_ids.is_empty() {
        clauses.push(format!(
            "m.publisher_id NOT IN ({})",
            pg_placeholders(sf.exclude_sender_ids.len(), next_param)
        ));
        for id in &sf.exclude_sender_ids {
            binds.push(PgBind::Text(id.clone()));
        }
    }

    let mut positive_targets = Vec::new();
    if !sf.recipient_ids.is_empty() {
        positive_targets.push(format!(
            "EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id IN ({}))",
            pg_placeholders(sf.recipient_ids.len(), next_param)
        ));
        for id in &sf.recipient_ids {
            binds.push(PgBind::Text(id.clone()));
        }
    }
    if !sf.group_ids.is_empty() || !sf.group_names.is_empty() {
        let mut gp = Vec::new();
        if !sf.group_ids.is_empty() {
            gp.push(format!(
                "mgm.group_id IN ({})",
                pg_placeholders(sf.group_ids.len(), next_param)
            ));
            for gid in &sf.group_ids {
                binds.push(PgBind::Text(gid.clone()));
            }
        }
        if !sf.group_names.is_empty() {
            gp.push(format!(
                "LOWER(mgm.group_name) IN ({})",
                pg_placeholders(sf.group_names.len(), next_param)
            ));
            for name in &sf.group_names {
                binds.push(PgBind::Text(name.to_lowercase()));
            }
        }
        positive_targets.push(format!(
            "EXISTS (SELECT 1 FROM message_group_mentions mgm WHERE mgm.room_id = m.room_id AND mgm.channel_id = m.channel_id AND mgm.message_id = m.id AND ({}))",
            gp.join(" OR ")
        ));
    }
    if !positive_targets.is_empty() {
        clauses.push(format!("({})", positive_targets.join(" OR ")));
    }

    if !sf.exclude_recipient_ids.is_empty() {
        clauses.push(format!(
            "NOT EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id IN ({}))",
            pg_placeholders(sf.exclude_recipient_ids.len(), next_param)
        ));
        for id in &sf.exclude_recipient_ids {
            binds.push(PgBind::Text(id.clone()));
        }
    }
    if !sf.exclude_group_ids.is_empty() || !sf.exclude_group_names.is_empty() {
        let mut gp = Vec::new();
        if !sf.exclude_group_ids.is_empty() {
            gp.push(format!(
                "mgm.group_id IN ({})",
                pg_placeholders(sf.exclude_group_ids.len(), next_param)
            ));
            for gid in &sf.exclude_group_ids {
                binds.push(PgBind::Text(gid.clone()));
            }
        }
        if !sf.exclude_group_names.is_empty() {
            gp.push(format!(
                "LOWER(mgm.group_name) IN ({})",
                pg_placeholders(sf.exclude_group_names.len(), next_param)
            ));
            for name in &sf.exclude_group_names {
                binds.push(PgBind::Text(name.to_lowercase()));
            }
        }
        clauses.push(format!(
            "NOT EXISTS (SELECT 1 FROM message_group_mentions mgm WHERE mgm.room_id = m.room_id AND mgm.channel_id = m.channel_id AND mgm.message_id = m.id AND ({}))",
            gp.join(" OR ")
        ));
    }

    for term in &sf.terms {
        let p = next_param();
        clauses.push(format!("LOWER(m.content) LIKE {p} ESCAPE '\\'"));
        binds.push(PgBind::Text(format!(
            "%{}%",
            escape_like(&term.to_lowercase())
        )));
    }
    for term in &sf.exclude_terms {
        let p = next_param();
        clauses.push(format!("NOT (LOWER(m.content) LIKE {p} ESCAPE '\\')"));
        binds.push(PgBind::Text(format!(
            "%{}%",
            escape_like(&term.to_lowercase())
        )));
    }

    if let Some(after) = sf.created_after {
        let p = next_param();
        clauses.push(format!("m.created_at >= {p}"));
        binds.push(PgBind::Ts(after));
    }
    if let Some(before) = sf.created_before {
        let p = next_param();
        clauses.push(format!("m.created_at < {p}"));
        binds.push(PgBind::Ts(before));
    }
    if let Some(seq_min) = sf.seq_min {
        let p = next_param();
        clauses.push(format!("m.seq >= {p}"));
        binds.push(PgBind::I64(seq_min));
    }
    if let Some(seq_max) = sf.seq_max {
        let p = next_param();
        clauses.push(format!("m.seq <= {p}"));
        binds.push(PgBind::I64(seq_max));
    }
    if let Some(has_reply) = sf.has_reply {
        if has_reply {
            clauses.push("m.reply_to_message_id IS NOT NULL".to_string());
        } else {
            clauses.push("m.reply_to_message_id IS NULL".to_string());
        }
    }
    if let Some(has_code) = sf.has_code {
        if has_code {
            clauses.push("strpos(m.content, '```') > 0".to_string());
        } else {
            clauses.push("strpos(m.content, '```') = 0".to_string());
        }
    }
    if let Some(has_image) = sf.has_image {
        if has_image {
            clauses
                .push("(strpos(m.content, '![') > 0 AND strpos(m.content, '](') > 0)".to_string());
        } else {
            clauses.push(
                "NOT (strpos(m.content, '![') > 0 AND strpos(m.content, '](') > 0)".to_string(),
            );
        }
    }
}

fn push_pg_message_filter_clauses(
    filter: &MessageFilter,
    clauses: &mut Vec<String>,
    binds: &mut Vec<PgBind>,
    next_param: &mut impl FnMut() -> String,
) {
    if let Some(mid) = &filter.member_id {
        let p1 = next_param();
        let p2 = next_param();
        clauses.push(format!(
            "(m.publisher_id = {p1} OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = {p2}))"
        ));
        binds.push(PgBind::Text(mid.clone()));
        binds.push(PgBind::Text(mid.clone()));
    }
    if let Some(kw) = filter
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let p1 = next_param();
        clauses.push(format!("strpos(m.content, {p1}) > 0"));
        binds.push(PgBind::Text(kw.to_string()));
    }
    if let Some(since) = filter.since {
        let p1 = next_param();
        clauses.push(format!("m.created_at >= {p1}"));
        binds.push(PgBind::Ts(since));
    }
    if let Some(until) = filter.until {
        let p1 = next_param();
        clauses.push(format!("m.created_at <= {p1}"));
        binds.push(PgBind::Ts(until));
    }
    if let Some(sf) = filter.search_filter.as_ref().filter(|f| !f.is_empty()) {
        push_pg_search_filter(sf, clauses, binds, next_param);
    }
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

fn delivery_from_sqlite(row: &SqliteRow) -> Delivery {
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

fn delivery_from_pg(row: &PgRow) -> Delivery {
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

fn parse_capabilities(raw: &str) -> Vec<CapabilityReference> {
    serde_json::from_str(raw).unwrap_or_default()
}

async fn insert_message_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    message: &Message,
) -> Result<(), DomainError> {
    let caps_json = serde_json::to_string(&message.capabilities).unwrap_or_else(|_| "[]".into());
    let created_str = format_ts(message.created_at);
    sqlx::query(
        "INSERT INTO messages (id, room_id, channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at, is_deleted)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
    )
    .bind(&message.id)
    .bind(room_id)
    .bind(channel_id)
    .bind(&message.sender_id)
    .bind(&message.reply_to_message_id)
    .bind(message.seq)
    .bind(&message.publication_id)
    .bind(&message.content)
    .bind(&caps_json)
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

async fn insert_message_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    message: &Message,
) -> Result<(), DomainError> {
    let caps_json = serde_json::to_string(&message.capabilities).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        "INSERT INTO messages (id, room_id, channel_id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at, is_deleted)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, false)",
    )
    .bind(&message.id)
    .bind(room_id)
    .bind(channel_id)
    .bind(&message.sender_id)
    .bind(&message.reply_to_message_id)
    .bind(message.seq)
    .bind(&message.publication_id)
    .bind(&message.content)
    .bind(&caps_json)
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

async fn update_delivery_sqlite_conn(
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

async fn update_delivery_pg_conn(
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

async fn append_room_event_sqlite_conn(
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

async fn append_room_event_pg_conn(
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

const SQLITE_BATCH_IN_CHUNK_SIZE: usize = 500;

async fn hydrate_messages_sqlite_conn(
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
    let mut sender_ids: Vec<String> = Vec::new();
    let mut seen_sender_ids: HashSet<String> = HashSet::new();

    for row in rows {
        let msg_id: String = row.get("id");
        if seen_msg_ids.insert(msg_id.clone()) {
            msg_ids.push(msg_id);
        } else {
            has_duplicate_msg_ids = true;
        }
        let sender_id: String = row.get("publisher_id");
        if seen_sender_ids.insert(sender_id.clone()) {
            sender_ids.push(sender_id);
        }
    }

    // 1. Batch-load sender display names
    let mut sender_names: HashMap<String, String> = HashMap::with_capacity(sender_ids.len());
    for chunk in sender_ids.chunks(SQLITE_BATCH_IN_CHUNK_SIZE) {
        let sql = format!(
            "SELECT id, name FROM members WHERE room_id = ? AND channel_id = ? AND id IN ({})",
            sqlite_placeholders(chunk.len())
        );
        let mut q = sqlx::query(&sql).bind(room_id).bind(channel_id);
        for sid in chunk {
            q = q.bind(sid);
        }
        let member_rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
        for r in member_rows {
            sender_names.insert(r.get("id"), r.get("name"));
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
        let sender_id: String = row.get("publisher_id");
        let sender_name = sender_names.get(&sender_id).cloned().unwrap_or_default();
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
        let created_raw: String = row.get("created_at");
        out.push(Message {
            id: msg_id,
            publication_id: row.get("publication_id"),
            seq: row.get("seq"),
            sender_id,
            sender_name,
            content: row.get("content"),
            capabilities: parse_capabilities(&caps_raw),
            mentioned_member_ids,
            mentioned_group_ids,
            group_mentions,
            recipient_ids,
            reply_to_message_id: row.get("reply_to_message_id"),
            created_at: parse_ts(&created_raw),
            deliveries,
        });
    }
    Ok(out)
}

async fn hydrate_message_sqlite_conn(
    conn: &mut SqliteConnection,
    room_id: &str,
    channel_id: &str,
    row: &SqliteRow,
) -> Result<Message, DomainError> {
    let mut hydrated = hydrate_messages_sqlite_conn(conn, room_id, channel_id, &[row]).await?;
    Ok(hydrated.remove(0))
}

async fn hydrate_messages_pg_conn(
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
    let mut sender_ids: Vec<String> = Vec::new();
    let mut seen_sender_ids: HashSet<String> = HashSet::new();

    for row in rows {
        let msg_id: String = row.get("id");
        if seen_msg_ids.insert(msg_id.clone()) {
            msg_ids.push(msg_id);
        } else {
            has_duplicate_msg_ids = true;
        }
        let sender_id: String = row.get("publisher_id");
        if seen_sender_ids.insert(sender_id.clone()) {
            sender_ids.push(sender_id);
        }
    }

    // 1. Batch-load sender display names
    let member_rows = sqlx::query(
        "SELECT id, name FROM members WHERE room_id = $1 AND channel_id = $2 AND id = ANY($3)",
    )
    .bind(room_id)
    .bind(channel_id)
    .bind(&sender_ids)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;
    let mut sender_names: HashMap<String, String> = HashMap::with_capacity(member_rows.len());
    for r in member_rows {
        sender_names.insert(r.get("id"), r.get("name"));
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
        let sender_id: String = row.get("publisher_id");
        let sender_name = sender_names.get(&sender_id).cloned().unwrap_or_default();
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
        out.push(Message {
            id: msg_id,
            publication_id: row.get("publication_id"),
            seq: row.get("seq"),
            sender_id,
            sender_name,
            content: row.get("content"),
            capabilities: parse_capabilities(&caps_raw),
            mentioned_member_ids,
            mentioned_group_ids,
            group_mentions,
            recipient_ids,
            reply_to_message_id: row.get("reply_to_message_id"),
            created_at: row.get("created_at"),
            deliveries,
        });
    }
    Ok(out)
}

async fn hydrate_message_pg_conn(
    conn: &mut PgConnection,
    room_id: &str,
    channel_id: &str,
    row: &PgRow,
) -> Result<Message, DomainError> {
    let mut hydrated = hydrate_messages_pg_conn(conn, room_id, channel_id, &[row]).await?;
    Ok(hydrated.remove(0))
}

async fn require_active_channel_sqlite_conn(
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

async fn require_active_channel_pg_conn(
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

impl Storage {
    // -------------------- Messages --------------------

    pub async fn next_message_seq(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        let max_seq: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT MAX(seq) FROM messages WHERE room_id = ? AND channel_id = ?",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT MAX(seq) FROM messages WHERE room_id = $1 AND channel_id = $2",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(max_seq.unwrap_or(0) + 1)
    }

    pub async fn count_messages(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM messages WHERE room_id = ? AND channel_id = ? AND is_deleted = 0",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM messages WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
        }
    }

    async fn publish_message_inner(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &mut Message,
        require_active: bool,
    ) -> Result<PublishOutcome, DomainError> {
        for d in &message.deliveries {
            d.validate_submission()?;
        }
        let event_at = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                if require_active {
                    require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                }
                if let Some(pub_id) = message.publication_id.as_deref() {
                    let existing_row = sqlx::query(
                        "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at, is_deleted
                         FROM messages
                         WHERE room_id = ? AND channel_id = ? AND publisher_id = ? AND publication_id = ?
                         ORDER BY is_deleted ASC, seq DESC LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&message.sender_id)
                    .bind(pub_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    if let Some(row) = existing_row {
                        let is_deleted: i64 = row.get("is_deleted");
                        if is_deleted != 0 {
                            return Err(DomainError::conflict(
                                "publication_cleared",
                                "该发布记录已清空，请使用新的发布标识",
                            ));
                        }
                        let existing =
                            hydrate_message_sqlite_conn(&mut tx, room_id, channel_id, &row).await?;
                        validate_publication_replay(
                            &existing,
                            &message.content,
                            &message.mentioned_member_ids,
                            &message.mentioned_group_ids,
                            message.reply_to_message_id.as_deref(),
                            &message.capabilities,
                        )?;
                        tx.commit().await.map_err(map_sqlx_error)?;
                        return Ok(PublishOutcome::Existing(existing));
                    }
                }

                if require_active {
                    if let Some(ref reply_id) = message.reply_to_message_id {
                        let exists: Option<i64> = sqlx::query_scalar(
                            "SELECT 1 FROM messages WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0 LIMIT 1",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(reply_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        if exists.is_none() {
                            return Err(DomainError::invalid_input(
                                "reply_message_not_found",
                                "引用的消息不存在",
                            ));
                        }
                    }
                }

                let max_seq: Option<i64> = sqlx::query_scalar(
                    "SELECT MAX(seq) FROM messages WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                message.seq = max_seq.unwrap_or(0) + 1;

                insert_message_sqlite_conn(&mut tx, room_id, channel_id, message).await?;
                append_room_event_sqlite_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "message",
                    &message.id,
                    Some(&message.id),
                    event_at,
                )
                .await?;
                for d in &message.deliveries {
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &d.id,
                        Some(&message.id),
                        event_at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(PublishOutcome::Created(message.clone()))
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                if require_active {
                    require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                }
                if let Some(pub_id) = message.publication_id.as_deref() {
                    let existing_row = sqlx::query(
                        "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at, is_deleted
                         FROM messages
                         WHERE room_id = $1 AND channel_id = $2 AND publisher_id = $3 AND publication_id = $4
                         ORDER BY is_deleted ASC, seq DESC LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&message.sender_id)
                    .bind(pub_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                    if let Some(row) = existing_row {
                        let is_deleted: bool = row.get("is_deleted");
                        if is_deleted {
                            return Err(DomainError::conflict(
                                "publication_cleared",
                                "该发布记录已清空，请使用新的发布标识",
                            ));
                        }
                        let existing =
                            hydrate_message_pg_conn(&mut tx, room_id, channel_id, &row).await?;
                        validate_publication_replay(
                            &existing,
                            &message.content,
                            &message.mentioned_member_ids,
                            &message.mentioned_group_ids,
                            message.reply_to_message_id.as_deref(),
                            &message.capabilities,
                        )?;
                        tx.commit().await.map_err(map_sqlx_error)?;
                        return Ok(PublishOutcome::Existing(existing));
                    }
                }

                if require_active {
                    if let Some(ref reply_id) = message.reply_to_message_id {
                        let exists: Option<i64> = sqlx::query_scalar(
                            "SELECT 1::bigint FROM messages WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted LIMIT 1",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(reply_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;
                        if exists.is_none() {
                            return Err(DomainError::invalid_input(
                                "reply_message_not_found",
                                "引用的消息不存在",
                            ));
                        }
                    }
                }

                let max_seq: Option<i64> = sqlx::query_scalar(
                    "SELECT MAX(seq) FROM messages WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                message.seq = max_seq.unwrap_or(0) + 1;

                insert_message_pg_conn(&mut tx, room_id, channel_id, message).await?;
                append_room_event_pg_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "message",
                    &message.id,
                    Some(&message.id),
                    event_at,
                )
                .await?;
                for d in &message.deliveries {
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &d.id,
                        Some(&message.id),
                        event_at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(PublishOutcome::Created(message.clone()))
            }
        }
    }

    /// Atomically lock the target channel, check `publication_id` idempotency, allocate
    /// `MAX(seq) + 1`, insert the message with mentions/recipients/deliveries, and append the
    /// `room_events` rows (`message` + initial `delivery` events) — all inside a single transaction.
    pub async fn publish_message_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &mut Message,
    ) -> Result<PublishOutcome, DomainError> {
        self.publish_message_inner(room_id, channel_id, message, false)
            .await
    }

    /// Same as [`Self::publish_message_atomic`] while enforcing inside the channel-locked
    /// transaction that the channel is active (not archived/deleted) and any `reply_to_message_id`
    /// still exists.
    pub async fn publish_message_active_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &mut Message,
    ) -> Result<PublishOutcome, DomainError> {
        self.publish_message_inner(room_id, channel_id, message, true)
            .await
    }

    /// Insert a message and all of its mentions, group mentions, recipients, and deliveries
    /// atomically inside a single channel-locked database transaction.
    pub async fn insert_message(
        &self,
        room_id: &str,
        channel_id: &str,
        message: &Message,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                insert_message_sqlite_conn(&mut tx, room_id, channel_id, message).await?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                insert_message_pg_conn(&mut tx, room_id, channel_id, message).await?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    /// Lightweight single-query existence check for a non-deleted message in a channel
    /// (avoids hydrating sender, mentions, recipients, and deliveries when only existence matters).
    pub async fn message_exists_in_channel(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
    ) -> Result<bool, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM messages
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(exists.is_some())
            }
            PoolRef::Postgres(p) => {
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1::BIGINT FROM messages
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted
                     LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(exists.is_some())
            }
        }
    }

    pub async fn find_message(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
    ) -> Result<Option<Message>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_sqlite_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_pg_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    pub async fn find_message_by_seq(
        &self,
        room_id: &str,
        channel_id: &str,
        seq: i64,
    ) -> Result<Option<Message>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND seq = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(seq)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_sqlite_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND seq = $3 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(seq)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_pg_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    pub async fn find_publication(
        &self,
        room_id: &str,
        channel_id: &str,
        publisher_id: &str,
        publication_id: &str,
    ) -> Result<Option<Message>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = ? AND channel_id = ? AND publisher_id = ? AND publication_id = ? AND is_deleted = 0",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_sqlite_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at
                     FROM messages WHERE room_id = $1 AND channel_id = $2 AND publisher_id = $3 AND publication_id = $4 AND NOT is_deleted",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    Some(r) => Ok(Some(
                        hydrate_message_pg_conn(&mut conn, room_id, channel_id, &r).await?,
                    )),
                    None => Ok(None),
                }
            }
        }
    }

    /// Look up a publication record including soft-deleted rows so callers can distinguish
    /// active replay (`PublicationRecord::Active`) from cleared/deleted (`PublicationRecord::Cleared`).
    pub async fn find_publication_state(
        &self,
        room_id: &str,
        channel_id: &str,
        publisher_id: &str,
        publication_id: &str,
    ) -> Result<Option<PublicationRecord>, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at, is_deleted
                     FROM messages
                     WHERE room_id = ? AND channel_id = ? AND publisher_id = ? AND publication_id = ?
                     ORDER BY is_deleted ASC, seq DESC LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    None => Ok(None),
                    Some(r) if r.get::<i64, _>("is_deleted") != 0 => {
                        Ok(Some(PublicationRecord::Cleared))
                    }
                    Some(r) => Ok(Some(PublicationRecord::Active(Box::new(
                        hydrate_message_sqlite_conn(&mut conn, room_id, channel_id, &r).await?,
                    )))),
                }
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let row = sqlx::query(
                    "SELECT id, publisher_id, reply_to_message_id, seq, publication_id, content, capabilities, created_at, is_deleted
                     FROM messages
                     WHERE room_id = $1 AND channel_id = $2 AND publisher_id = $3 AND publication_id = $4
                     ORDER BY is_deleted ASC, seq DESC LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(publisher_id)
                .bind(publication_id)
                .fetch_optional(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;
                match row {
                    None => Ok(None),
                    Some(r) if r.get::<bool, _>("is_deleted") => {
                        Ok(Some(PublicationRecord::Cleared))
                    }
                    Some(r) => Ok(Some(PublicationRecord::Active(Box::new(
                        hydrate_message_pg_conn(&mut conn, room_id, channel_id, &r).await?,
                    )))),
                }
            }
        }
    }

    /// Fetch hydrated message updates filtered by visibility, literal keyword, and `retained_ids`,
    /// ordered by `seq ASC`, aligned with `repositories/messages.py::list_updates`.
    pub async fn list_message_updates(
        &self,
        room_id: &str,
        channel_id: &str,
        message_ids: &[String],
        retained_ids: &[String],
        member_id: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<Vec<Message>, DomainError> {
        if message_ids.is_empty() {
            return Ok(Vec::new());
        }
        let kw_trimmed = keyword.map(str::trim).filter(|s| !s.is_empty());
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                    format!("m.id IN ({})", sqlite_placeholders(message_ids.len())),
                ];
                let mut binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                for id in message_ids {
                    binds.push(BindValue::Text(id.clone()));
                }

                let mut match_criteria = Vec::new();
                if let Some(mid) = member_id {
                    match_criteria.push(
                        "(m.publisher_id = ? OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = ?))"
                            .to_string(),
                    );
                    binds.push(BindValue::Text(mid.to_string()));
                    binds.push(BindValue::Text(mid.to_string()));
                }
                if let Some(kw) = kw_trimmed {
                    match_criteria.push("instr(m.content, ?) > 0".to_string());
                    binds.push(BindValue::Text(kw.to_string()));
                }
                if !match_criteria.is_empty() {
                    let matched = format!("({})", match_criteria.join(" AND "));
                    if retained_ids.is_empty() {
                        clauses.push(matched);
                    } else {
                        clauses.push(format!(
                            "({matched} OR m.id IN ({}))",
                            sqlite_placeholders(retained_ids.len())
                        ));
                        for id in retained_ids {
                            binds.push(BindValue::Text(id.clone()));
                        }
                    }
                }

                let sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq ASC",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        BindValue::Text(s) => q.bind(s),
                        BindValue::I64(n) => q.bind(*n),
                    };
                }
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                let row_refs: Vec<&SqliteRow> = rows.iter().collect();
                hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                    format!(
                        "m.id IN ({})",
                        pg_placeholders(message_ids.len(), &mut next_param)
                    ),
                ];
                let mut binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                for id in message_ids {
                    binds.push(PgBind::Text(id.clone()));
                }

                let mut match_criteria = Vec::new();
                if let Some(mid) = member_id {
                    let p1 = next_param();
                    let p2 = next_param();
                    match_criteria.push(format!(
                        "(m.publisher_id = {p1} OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = {p2}))"
                    ));
                    binds.push(PgBind::Text(mid.to_string()));
                    binds.push(PgBind::Text(mid.to_string()));
                }
                if let Some(kw) = kw_trimmed {
                    let p1 = next_param();
                    match_criteria.push(format!("strpos(m.content, {p1}) > 0"));
                    binds.push(PgBind::Text(kw.to_string()));
                }
                if !match_criteria.is_empty() {
                    let matched = format!("({})", match_criteria.join(" AND "));
                    if retained_ids.is_empty() {
                        clauses.push(matched);
                    } else {
                        clauses.push(format!(
                            "({matched} OR m.id IN ({}))",
                            pg_placeholders(retained_ids.len(), &mut next_param)
                        ));
                        for id in retained_ids {
                            binds.push(PgBind::Text(id.clone()));
                        }
                    }
                }

                let sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq ASC",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        PgBind::Text(s) => q.bind(s),
                        PgBind::I64(n) => q.bind(*n),
                        PgBind::Ts(dt) => q.bind(*dt),
                    };
                }
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                let row_refs: Vec<&PgRow> = rows.iter().collect();
                hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await
            }
        }
    }

    /// Paginated active delivery queue query aligned with `application/rooms/queries.py::queue`.
    ///
    /// Computes exact `total_messages` across all non-deleted messages with at least one
    /// non-deleted active delivery (`pending`, `submitting`, `queued`), optionally scoped by
    /// `member_id` visibility, and returns descending `seq` pages with `before_seq` cursoring.
    pub async fn select_active_queue_page(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: Option<&str>,
        before_seq: Option<i64>,
        limit: i64,
    ) -> Result<QueueMessagePage, DomainError> {
        let bounded = limit.clamp(1, 200);
        let limit_usize = bounded as usize;
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut base_clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                    "EXISTS (SELECT 1 FROM deliveries d WHERE d.room_id = m.room_id AND d.channel_id = m.channel_id AND d.message_id = m.id AND d.is_deleted = 0 AND d.status IN ('pending', 'submitting', 'queued'))".to_string(),
                ];
                let mut base_binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                if let Some(mid) = member_id {
                    base_clauses.push(
                        "(m.publisher_id = ? OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = ?))"
                            .to_string(),
                    );
                    base_binds.push(BindValue::Text(mid.to_string()));
                    base_binds.push(BindValue::Text(mid.to_string()));
                }

                let count_sql = format!(
                    "SELECT COUNT(*) FROM messages m WHERE {}",
                    base_clauses.join(" AND ")
                );
                let mut cq = sqlx::query_scalar::<_, i64>(&count_sql);
                for b in &base_binds {
                    cq = match b {
                        BindValue::Text(s) => cq.bind(s),
                        BindValue::I64(n) => cq.bind(*n),
                    };
                }
                let total_messages = cq.fetch_one(&mut *conn).await.map_err(map_sqlx_error)?;
                if total_messages == 0 {
                    return Ok(QueueMessagePage {
                        messages: Vec::new(),
                        total_messages: 0,
                        has_more: false,
                        next_before_seq: None,
                    });
                }

                let mut page_clauses = base_clauses;
                let mut page_binds = base_binds;
                if let Some(bseq) = before_seq {
                    page_clauses.push("m.seq < ?".to_string());
                    page_binds.push(BindValue::I64(bseq));
                }
                let page_sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT ?",
                    page_clauses.join(" AND ")
                );
                let mut pq = sqlx::query(&page_sql);
                for b in &page_binds {
                    pq = match b {
                        BindValue::Text(s) => pq.bind(s),
                        BindValue::I64(n) => pq.bind(*n),
                    };
                }
                let rows = pq
                    .bind(bounded + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;
                let has_more = rows.len() > limit_usize;
                let take_len = rows.len().min(limit_usize);
                let row_refs: Vec<&SqliteRow> = rows[..take_len].iter().collect();
                let messages =
                    hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                let next_before_seq = if has_more {
                    messages.last().map(|m| m.seq)
                } else {
                    None
                };
                Ok(QueueMessagePage {
                    messages,
                    total_messages,
                    has_more,
                    next_before_seq,
                })
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut base_clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                    "EXISTS (SELECT 1 FROM deliveries d WHERE d.room_id = m.room_id AND d.channel_id = m.channel_id AND d.message_id = m.id AND NOT d.is_deleted AND d.status IN ('pending', 'submitting', 'queued'))".to_string(),
                ];
                let mut base_binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                if let Some(mid) = member_id {
                    let p1 = next_param();
                    let p2 = next_param();
                    base_clauses.push(format!(
                        "(m.publisher_id = {p1} OR EXISTS (SELECT 1 FROM message_recipients mr WHERE mr.room_id = m.room_id AND mr.channel_id = m.channel_id AND mr.message_id = m.id AND mr.member_id = {p2}))"
                    ));
                    base_binds.push(PgBind::Text(mid.to_string()));
                    base_binds.push(PgBind::Text(mid.to_string()));
                }

                let count_sql = format!(
                    "SELECT COUNT(*)::BIGINT FROM messages m WHERE {}",
                    base_clauses.join(" AND ")
                );
                let mut cq = sqlx::query_scalar::<_, i64>(&count_sql);
                for b in &base_binds {
                    cq = match b {
                        PgBind::Text(s) => cq.bind(s),
                        PgBind::I64(n) => cq.bind(*n),
                        PgBind::Ts(dt) => cq.bind(*dt),
                    };
                }
                let total_messages = cq.fetch_one(&mut *conn).await.map_err(map_sqlx_error)?;
                if total_messages == 0 {
                    return Ok(QueueMessagePage {
                        messages: Vec::new(),
                        total_messages: 0,
                        has_more: false,
                        next_before_seq: None,
                    });
                }

                let mut page_clauses = base_clauses;
                let mut page_binds = base_binds;
                if let Some(bseq) = before_seq {
                    let p = next_param();
                    page_clauses.push(format!("m.seq < {p}"));
                    page_binds.push(PgBind::I64(bseq));
                }
                let limit_p = next_param();
                let page_sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT {limit_p}",
                    page_clauses.join(" AND ")
                );
                let mut pq = sqlx::query(&page_sql);
                for b in &page_binds {
                    pq = match b {
                        PgBind::Text(s) => pq.bind(s),
                        PgBind::I64(n) => pq.bind(*n),
                        PgBind::Ts(dt) => pq.bind(*dt),
                    };
                }
                let rows = pq
                    .bind(bounded + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;
                let has_more = rows.len() > limit_usize;
                let take_len = rows.len().min(limit_usize);
                let row_refs: Vec<&PgRow> = rows[..take_len].iter().collect();
                let messages =
                    hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                let next_before_seq = if has_more {
                    messages.last().map(|m| m.seq)
                } else {
                    None
                };
                Ok(QueueMessagePage {
                    messages,
                    total_messages,
                    has_more,
                    next_before_seq,
                })
            }
        }
    }

    /// Advanced message window query supporting `member_id`, literal `keyword`,
    /// 17-field `search_filter`, `before_seq`, `after_seq`, `since`, `until`, and bounded `limit`.
    pub async fn select_message_window(
        &self,
        room_id: &str,
        channel_id: &str,
        filter: &MessageFilter,
    ) -> Result<Vec<Message>, DomainError> {
        let limit = filter.normalized_limit();
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                ];
                let mut binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                push_sqlite_message_filter_clauses(filter, &mut clauses, &mut binds);
                if let Some(bseq) = filter.before_seq {
                    clauses.push("m.seq < ?".to_string());
                    binds.push(BindValue::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    clauses.push("m.seq > ?".to_string());
                    binds.push(BindValue::I64(aseq));
                }
                let sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT ?",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        BindValue::Text(s) => q.bind(s),
                        BindValue::I64(n) => q.bind(*n),
                    };
                }
                q = q.bind(limit);
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                let row_refs: Vec<&SqliteRow> = rows.iter().rev().collect();
                hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                ];
                let mut binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                push_pg_message_filter_clauses(filter, &mut clauses, &mut binds, &mut next_param);
                if let Some(bseq) = filter.before_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq < {p1}"));
                    binds.push(PgBind::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq > {p1}"));
                    binds.push(PgBind::I64(aseq));
                }
                let limit_p = next_param();
                let sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq DESC LIMIT {limit_p}",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        PgBind::Text(s) => q.bind(s),
                        PgBind::I64(n) => q.bind(*n),
                        PgBind::Ts(dt) => q.bind(*dt),
                    };
                }
                q = q.bind(limit);
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;
                let row_refs: Vec<&PgRow> = rows.iter().rev().collect();
                hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await
            }
        }
    }

    /// Paginated message window query returning exact `has_more` and `has_newer` flags
    /// matching `src/conflua/infrastructure/persistence/repositories/messages.py::select_window`.
    pub async fn select_message_window_page(
        &self,
        room_id: &str,
        channel_id: &str,
        filter: &MessageFilter,
        forward: bool,
    ) -> Result<MessageWindowPage, DomainError> {
        let limit = filter.normalized_limit();
        let limit_usize = limit as usize;
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut base_clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                ];
                let mut base_binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                push_sqlite_message_filter_clauses(filter, &mut base_clauses, &mut base_binds);

                let mut clauses = base_clauses.clone();
                let mut binds = base_binds.clone();
                if let Some(bseq) = filter.before_seq {
                    clauses.push("m.seq < ?".to_string());
                    binds.push(BindValue::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    clauses.push("m.seq > ?".to_string());
                    binds.push(BindValue::I64(aseq));
                }
                let order = if forward { "ASC" } else { "DESC" };
                let sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq {order} LIMIT ?",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        BindValue::Text(s) => q.bind(s),
                        BindValue::I64(n) => q.bind(*n),
                    };
                }
                q = q.bind(limit + 1);
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;

                let (has_more, has_newer) = if let (Some(aseq), true) = (filter.after_seq, forward)
                {
                    let has_newer = rows.len() > limit_usize;
                    let exists_sql = format!(
                        "SELECT 1 FROM messages m WHERE {} AND m.seq <= ? LIMIT 1",
                        base_clauses.join(" AND ")
                    );
                    let mut eq = sqlx::query_scalar::<_, i64>(&exists_sql);
                    for b in &base_binds {
                        eq = match b {
                            BindValue::Text(s) => eq.bind(s),
                            BindValue::I64(n) => eq.bind(*n),
                        };
                    }
                    let has_more = eq
                        .bind(aseq)
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(map_sqlx_error)?
                        .is_some();
                    (has_more, has_newer)
                } else {
                    let has_more = rows.len() > limit_usize;
                    let has_newer = if let Some(bseq) = filter.before_seq {
                        let exists_sql = format!(
                            "SELECT 1 FROM messages m WHERE {} AND m.seq >= ? LIMIT 1",
                            base_clauses.join(" AND ")
                        );
                        let mut eq = sqlx::query_scalar::<_, i64>(&exists_sql);
                        for b in &base_binds {
                            eq = match b {
                                BindValue::Text(s) => eq.bind(s),
                                BindValue::I64(n) => eq.bind(*n),
                            };
                        }
                        eq.bind(bseq)
                            .fetch_optional(&mut *conn)
                            .await
                            .map_err(map_sqlx_error)?
                            .is_some()
                    } else {
                        false
                    };
                    (has_more, has_newer)
                };

                let take_len = rows.len().min(limit_usize);
                let row_refs: Vec<&SqliteRow> = if forward {
                    rows[..take_len].iter().collect()
                } else {
                    rows[..take_len].iter().rev().collect()
                };
                let out =
                    hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                Ok(MessageWindowPage {
                    messages: out,
                    has_more,
                    has_newer,
                })
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut base_clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                ];
                let mut base_binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                push_pg_message_filter_clauses(
                    filter,
                    &mut base_clauses,
                    &mut base_binds,
                    &mut next_param,
                );

                let base_param_count = base_binds.len() + 1;
                let mut clauses = base_clauses.clone();
                let mut binds = base_binds.clone();
                if let Some(bseq) = filter.before_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq < {p1}"));
                    binds.push(PgBind::I64(bseq));
                }
                if let Some(aseq) = filter.after_seq {
                    let p1 = next_param();
                    clauses.push(format!("m.seq > {p1}"));
                    binds.push(PgBind::I64(aseq));
                }
                let limit_p = next_param();
                let order = if forward { "ASC" } else { "DESC" };
                let sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {} ORDER BY m.seq {order} LIMIT {limit_p}",
                    clauses.join(" AND ")
                );
                let mut q = sqlx::query(&sql);
                for b in &binds {
                    q = match b {
                        PgBind::Text(s) => q.bind(s),
                        PgBind::I64(n) => q.bind(*n),
                        PgBind::Ts(dt) => q.bind(*dt),
                    };
                }
                q = q.bind(limit + 1);
                let rows = q.fetch_all(&mut *conn).await.map_err(map_sqlx_error)?;

                let (has_more, has_newer) = if let (Some(aseq), true) = (filter.after_seq, forward)
                {
                    let has_newer = rows.len() > limit_usize;
                    let exists_sql = format!(
                        "SELECT 1::bigint FROM messages m WHERE {} AND m.seq <= ${base_param_count} LIMIT 1",
                        base_clauses.join(" AND ")
                    );
                    let mut eq = sqlx::query_scalar::<_, i64>(&exists_sql);
                    for b in &base_binds {
                        eq = match b {
                            PgBind::Text(s) => eq.bind(s),
                            PgBind::I64(n) => eq.bind(*n),
                            PgBind::Ts(dt) => eq.bind(*dt),
                        };
                    }
                    let has_more = eq
                        .bind(aseq)
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(map_sqlx_error)?
                        .is_some();
                    (has_more, has_newer)
                } else {
                    let has_more = rows.len() > limit_usize;
                    let has_newer = if let Some(bseq) = filter.before_seq {
                        let exists_sql = format!(
                            "SELECT 1::bigint FROM messages m WHERE {} AND m.seq >= ${base_param_count} LIMIT 1",
                            base_clauses.join(" AND ")
                        );
                        let mut eq = sqlx::query_scalar::<_, i64>(&exists_sql);
                        for b in &base_binds {
                            eq = match b {
                                PgBind::Text(s) => eq.bind(s),
                                PgBind::I64(n) => eq.bind(*n),
                                PgBind::Ts(dt) => eq.bind(*dt),
                            };
                        }
                        eq.bind(bseq)
                            .fetch_optional(&mut *conn)
                            .await
                            .map_err(map_sqlx_error)?
                            .is_some()
                    } else {
                        false
                    };
                    (has_more, has_newer)
                };

                let take_len = rows.len().min(limit_usize);
                let row_refs: Vec<&PgRow> = if forward {
                    rows[..take_len].iter().collect()
                } else {
                    rows[..take_len].iter().rev().collect()
                };
                let out =
                    hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                Ok(MessageWindowPage {
                    messages: out,
                    has_more,
                    has_newer,
                })
            }
        }
    }

    /// Bidirectional message window centered on `around_seq`, matching
    /// `src/conflua/infrastructure/persistence/repositories/messages.py::select_around_window`.
    pub async fn select_around_message_window(
        &self,
        room_id: &str,
        channel_id: &str,
        around_seq: i64,
        filter: &MessageFilter,
    ) -> Result<MessageWindowPage, DomainError> {
        let limit = filter.normalized_limit();
        let limit_usize = limit as usize;
        if limit_usize == 0 {
            return Ok(MessageWindowPage {
                messages: Vec::new(),
                has_more: false,
                has_newer: false,
            });
        }
        let split_counts = |older_len: usize, newer_len: usize| -> (usize, usize, bool, bool) {
            let older_quota = limit_usize.div_ceil(2);
            let newer_quota = limit_usize - older_quota;
            let mut older_take = older_len.min(older_quota);
            let mut newer_take = newer_len.min(newer_quota);
            let mut remaining = limit_usize - (older_take + newer_take);
            if remaining > 0 && older_len > older_take {
                let extra_older = (older_len - older_take).min(remaining);
                older_take += extra_older;
                remaining -= extra_older;
            }
            if remaining > 0 && newer_len > newer_take {
                let extra_newer = (newer_len - newer_take).min(remaining);
                newer_take += extra_newer;
            }
            (
                older_take,
                newer_take,
                older_len > older_take,
                newer_len > newer_take,
            )
        };

        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut base_clauses = vec![
                    "m.room_id = ?".to_string(),
                    "m.channel_id = ?".to_string(),
                    "m.is_deleted = 0".to_string(),
                ];
                let mut base_binds: Vec<BindValue> = vec![
                    BindValue::Text(room_id.to_string()),
                    BindValue::Text(channel_id.to_string()),
                ];
                push_sqlite_message_filter_clauses(filter, &mut base_clauses, &mut base_binds);

                let base_where = base_clauses.join(" AND ");
                let older_sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {base_where} AND m.seq <= ? ORDER BY m.seq DESC LIMIT ?"
                );
                let newer_sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {base_where} AND m.seq > ? ORDER BY m.seq ASC LIMIT ?"
                );

                let mut oq = sqlx::query(&older_sql);
                for b in &base_binds {
                    oq = match b {
                        BindValue::Text(s) => oq.bind(s),
                        BindValue::I64(n) => oq.bind(*n),
                    };
                }
                let older_rows = oq
                    .bind(around_seq)
                    .bind(limit + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;

                let mut nq = sqlx::query(&newer_sql);
                for b in &base_binds {
                    nq = match b {
                        BindValue::Text(s) => nq.bind(s),
                        BindValue::I64(n) => nq.bind(*n),
                    };
                }
                let newer_rows = nq
                    .bind(around_seq)
                    .bind(limit + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;

                let (older_take, newer_take, has_more, has_newer) =
                    split_counts(older_rows.len(), newer_rows.len());
                let mut row_refs: Vec<&SqliteRow> = Vec::with_capacity(older_take + newer_take);
                row_refs.extend(older_rows[..older_take].iter().rev());
                row_refs.extend(newer_rows[..newer_take].iter());
                let out =
                    hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                Ok(MessageWindowPage {
                    messages: out,
                    has_more,
                    has_newer,
                })
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let mut idx = 1usize;
                let mut next_param = || {
                    let s = format!("${idx}");
                    idx += 1;
                    s
                };
                let mut base_clauses = vec![
                    format!("m.room_id = {}", next_param()),
                    format!("m.channel_id = {}", next_param()),
                    "NOT m.is_deleted".to_string(),
                ];
                let mut base_binds: Vec<PgBind> = vec![
                    PgBind::Text(room_id.to_string()),
                    PgBind::Text(channel_id.to_string()),
                ];
                push_pg_message_filter_clauses(
                    filter,
                    &mut base_clauses,
                    &mut base_binds,
                    &mut next_param,
                );
                let seq_p = next_param();
                let limit_p = next_param();
                let base_where = base_clauses.join(" AND ");
                let older_sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {base_where} AND m.seq <= {seq_p} ORDER BY m.seq DESC LIMIT {limit_p}"
                );
                let newer_sql = format!(
                    "SELECT m.id, m.publisher_id, m.reply_to_message_id, m.seq, m.publication_id, m.content, m.capabilities, m.created_at
                     FROM messages m WHERE {base_where} AND m.seq > {seq_p} ORDER BY m.seq ASC LIMIT {limit_p}"
                );

                let mut oq = sqlx::query(&older_sql);
                for b in &base_binds {
                    oq = match b {
                        PgBind::Text(s) => oq.bind(s),
                        PgBind::I64(n) => oq.bind(*n),
                        PgBind::Ts(dt) => oq.bind(*dt),
                    };
                }
                let older_rows = oq
                    .bind(around_seq)
                    .bind(limit + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;

                let mut nq = sqlx::query(&newer_sql);
                for b in &base_binds {
                    nq = match b {
                        PgBind::Text(s) => nq.bind(s),
                        PgBind::I64(n) => nq.bind(*n),
                        PgBind::Ts(dt) => nq.bind(*dt),
                    };
                }
                let newer_rows = nq
                    .bind(around_seq)
                    .bind(limit + 1)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;

                let (older_take, newer_take, has_more, has_newer) =
                    split_counts(older_rows.len(), newer_rows.len());
                let mut row_refs: Vec<&PgRow> = Vec::with_capacity(older_take + newer_take);
                row_refs.extend(older_rows[..older_take].iter().rev());
                row_refs.extend(newer_rows[..newer_take].iter());
                let out =
                    hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                Ok(MessageWindowPage {
                    messages: out,
                    has_more,
                    has_newer,
                })
            }
        }
    }

    /// Startup recovery: atomically mark all non-deleted `submitting` deliveries as `unknown`
    /// with [`INTERRUPTED_SUBMISSION_ERROR`] and append a `'delivery'` room event for each one.
    ///
    /// Returns `(room_id, channel_id, delivery_id, message_id)` tuples matching Python
    /// `DeliveryRepository.interrupt_submitting`.
    pub async fn interrupt_submitting_deliveries(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<(String, String, String, String)>, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let rows = sqlx::query(
                    "SELECT room_id, channel_id, id, message_id
                     FROM deliveries
                     WHERE status = 'submitting' AND delivery_mode = 'push' AND is_deleted = 0
                     ORDER BY rowid ASC",
                )
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if rows.is_empty() {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(Vec::new());
                }
                let changed: Vec<(String, String, String, String)> = rows
                    .iter()
                    .map(|r| {
                        (
                            r.get::<String, _>("room_id"),
                            r.get::<String, _>("channel_id"),
                            r.get::<String, _>("id"),
                            r.get::<String, _>("message_id"),
                        )
                    })
                    .collect();
                sqlx::query(
                    "UPDATE deliveries
                     SET status = 'unknown', updated_at = ?, error = ?
                     WHERE status = 'submitting' AND delivery_mode = 'push' AND is_deleted = 0",
                )
                .bind(format_ts(now))
                .bind(INTERRUPTED_SUBMISSION_ERROR)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for (room_id, channel_id, delivery_id, message_id) in &changed {
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(changed.iter().map(|(_, cid, _, _)| cid.as_str()));
                Ok(changed)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                let target_rows = sqlx::query(
                    "SELECT DISTINCT room_id, channel_id
                     FROM deliveries
                     WHERE status = 'submitting' AND delivery_mode = 'push' AND NOT is_deleted
                     ORDER BY room_id ASC, channel_id ASC",
                )
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if target_rows.is_empty() {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(Vec::new());
                }
                let targets: Vec<(String, String)> = target_rows
                    .iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id")))
                    .collect();
                lock_channels_pg(&mut tx, &targets).await?;
                let rows = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'unknown', updated_at = $1, error = $2
                     WHERE status = 'submitting' AND delivery_mode = 'push' AND NOT is_deleted
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(now)
                .bind(INTERRUPTED_SUBMISSION_ERROR)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let changed: Vec<(String, String, String, String)> = rows
                    .iter()
                    .map(|r| {
                        (
                            r.get::<String, _>("room_id"),
                            r.get::<String, _>("channel_id"),
                            r.get::<String, _>("id"),
                            r.get::<String, _>("message_id"),
                        )
                    })
                    .collect();
                for (room_id, channel_id, delivery_id, message_id) in &changed {
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_events(changed.iter().map(|(_, cid, _, _)| cid.as_str()));
                Ok(changed)
            }
        }
    }

    /// Atomically soft-delete a message, soft-delete all of its deliveries, and append a
    /// `'message_deleted'` room event — aligned with `application/messages/service.py::delete_message`.
    pub async fn delete_message_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let ts = format_ts(deleted_at);
                let affected = sqlx::query(
                    "UPDATE messages SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if affected == 0 {
                    return Err(DomainError::not_found("message_not_found", "消息不存在"));
                }
                sqlx::query(
                    "UPDATE deliveries SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND message_id = ? AND is_deleted = 0",
                )
                .bind(&ts)
                .bind(&ts)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                append_room_event_sqlite_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "message_deleted",
                    message_id,
                    Some(message_id),
                    deleted_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let affected = sqlx::query(
                    "UPDATE messages SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if affected == 0 {
                    return Err(DomainError::not_found("message_not_found", "消息不存在"));
                }
                sqlx::query(
                    "UPDATE deliveries SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND message_id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                append_room_event_pg_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "message_deleted",
                    message_id,
                    Some(message_id),
                    deleted_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
            }
        }
        Ok(())
    }

    pub async fn mark_message_deleted(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        deleted_at: DateTime<Utc>,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                sqlx::query(
                    "UPDATE messages SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                )
                .bind(format_ts(deleted_at))
                .bind(format_ts(deleted_at))
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                sqlx::query(
                    "UPDATE messages SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4 AND NOT is_deleted",
                )
                .bind(deleted_at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

    // -------------------- Deliveries --------------------

    /// Lightweight read-only probe returning distinct active `(room_id, channel_id)` pairs that
    /// currently have at least one eligible `pending` delivery (no write locks, no full room scan).
    pub async fn list_pending_delivery_channels(
        &self,
        excluded_sessions: &HashSet<String>,
    ) -> Result<Vec<(String, String)>, DomainError> {
        let now = Utc::now();
        let mut excluded: Vec<&str> = excluded_sessions.iter().map(String::as_str).collect();
        excluded.sort_unstable();

        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let now_str = format_ts(now);
                let excl_clause = if excluded.is_empty() {
                    String::new()
                } else {
                    let placeholders = vec!["?"; excluded.len()].join(", ");
                    format!(" AND d.target_session_id NOT IN ({placeholders})")
                };
                let sql = format!(
                    "SELECT DISTINCT d.room_id, d.channel_id
                     FROM deliveries d
                     JOIN messages m
                       ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                     JOIN channels c
                       ON c.room_id = d.room_id AND c.id = d.channel_id
                     JOIN rooms r
                       ON r.id = d.room_id
                     JOIN members mb
                       ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                     WHERE d.status = 'pending'
                       AND d.delivery_mode = 'push'
                       AND mb.hosting_mode = 'managed'
                       AND d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND c.is_deleted = 0
                       AND c.status = 'active'
                       AND r.is_deleted = 0
                       AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= ?)
                       AND NOT EXISTS (
                           SELECT 1 FROM deliveries active
                           WHERE active.target_session_id = d.target_session_id
                             AND active.status = 'submitting'
                             AND active.is_deleted = 0
                       ){excl_clause}
                     ORDER BY d.room_id ASC, d.channel_id ASC"
                );
                let mut q = sqlx::query(&sql).bind(&now_str);
                for sid in &excluded {
                    q = q.bind(*sid);
                }
                let rows = q.fetch_all(p).await.map_err(map_sqlx_error)?;
                Ok(rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id")))
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = if excluded.is_empty() {
                    sqlx::query(
                        "SELECT DISTINCT d.room_id, d.channel_id
                         FROM deliveries d
                         JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         JOIN rooms r
                           ON r.id = d.room_id
                         JOIN members mb
                           ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                         WHERE d.status = 'pending'
                           AND d.delivery_mode = 'push'
                           AND mb.hosting_mode = 'managed'
                           AND NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $1)
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries active
                               WHERE active.target_session_id = d.target_session_id
                                 AND active.status = 'submitting'
                                 AND NOT active.is_deleted
                           )
                         ORDER BY d.room_id ASC, d.channel_id ASC",
                    )
                    .bind(now)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "SELECT DISTINCT d.room_id, d.channel_id
                         FROM deliveries d
                         JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         JOIN rooms r
                           ON r.id = d.room_id
                         JOIN members mb
                           ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                         WHERE d.status = 'pending'
                           AND d.delivery_mode = 'push'
                           AND mb.hosting_mode = 'managed'
                           AND NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $1)
                           AND NOT (d.target_session_id = ANY($2::text[]))
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries active
                               WHERE active.target_session_id = d.target_session_id
                                 AND active.status = 'submitting'
                                 AND NOT active.is_deleted
                           )
                         ORDER BY d.room_id ASC, d.channel_id ASC",
                    )
                    .bind(now)
                    .bind(&excluded)
                    .fetch_all(p)
                    .await
                    .map_err(map_sqlx_error)?
                };
                Ok(rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id")))
                    .collect())
            }
        }
    }

    /// Lock `(room_id, channel_id)` and atomically transition the earliest eligible `pending`
    /// delivery to `submitting` (`WHERE status = 'pending' AND is_deleted = false`), returning
    /// the full claim payload needed for dispatch.
    pub async fn claim_next_pending_delivery_in_channel(
        &self,
        room_id: &str,
        channel_id: &str,
        excluded_sessions: &HashSet<String>,
        now: DateTime<Utc>,
    ) -> Result<Option<ClaimedDeliveryRow>, DomainError> {
        let mut excluded: Vec<&str> = excluded_sessions.iter().map(String::as_str).collect();
        excluded.sort_unstable();

        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let now_str = format_ts(now);
                let excl_clause = if excluded.is_empty() {
                    String::new()
                } else {
                    let placeholders = vec!["?"; excluded.len()].join(", ");
                    format!(" AND d.target_session_id NOT IN ({placeholders})")
                };
                let select_sql = format!(
                    "SELECT d.id AS delivery_id, d.message_id, d.target_member_id, d.target_session_id
                     FROM deliveries d
                     JOIN messages m
                       ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                     JOIN channels c
                       ON c.room_id = d.room_id AND c.id = d.channel_id
                     JOIN rooms r
                       ON r.id = d.room_id
                     JOIN members mb
                       ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                     WHERE d.room_id = ?
                       AND d.channel_id = ?
                       AND d.status = 'pending'
                       AND d.delivery_mode = 'push'
                       AND mb.hosting_mode = 'managed'
                       AND d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND c.is_deleted = 0
                       AND c.status = 'active'
                       AND r.is_deleted = 0
                       AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= ?)
                       AND NOT EXISTS (
                           SELECT 1 FROM deliveries active
                           WHERE active.target_session_id = d.target_session_id
                             AND active.status = 'submitting'
                             AND active.is_deleted = 0
                       ){excl_clause}
                     ORDER BY d.rowid ASC
                     LIMIT 1"
                );
                let mut q = sqlx::query(&select_sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&now_str);
                for sid in &excluded {
                    q = q.bind(*sid);
                }
                let Some(cand) = q.fetch_optional(&mut *tx).await.map_err(map_sqlx_error)? else {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(None);
                };

                let delivery_id: String = cand.get("delivery_id");
                let message_id: String = cand.get("message_id");
                let target_member_id: String = cand.get("target_member_id");
                let target_session_id: String = cand.get("target_session_id");

                let updated = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'submitting',
                         updated_at = ?,
                         attempt_count = attempt_count + 1,
                         next_attempt_at = NULL
                     WHERE room_id = ? AND channel_id = ? AND id = ?
                       AND status = 'pending' AND delivery_mode = 'push' AND is_deleted = 0",
                )
                .bind(&now_str)
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if updated != 1 {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(None);
                }

                let delivery_row = sqlx::query(
                    "SELECT id, target_member_id, target_session_id, client_message_id, status, delivery_mode, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, deleted_at
                     FROM deliveries
                     WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let delivery = delivery_from_sqlite(&delivery_row);

                let msg_row = sqlx::query(
                    "SELECT seq, publisher_id, content, capabilities, reply_to_message_id
                     FROM messages
                     WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&message_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let message_seq: i64 = msg_row.get("seq");
                let sender_id: String = msg_row.get("publisher_id");
                let message_content: String = msg_row.get("content");
                let caps_raw: String = msg_row.get("capabilities");
                let reply_to_message_id: Option<String> = msg_row.get("reply_to_message_id");

                let reply_to_message_seq = if let Some(ref reply_id) = reply_to_message_id {
                    sqlx::query_scalar(
                        "SELECT seq FROM messages
                         WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(reply_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    None
                };

                let sender_name: String = sqlx::query_scalar(
                    "SELECT name FROM members WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&sender_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .unwrap_or_default();

                let recipient_row = sqlx::query(
                    "SELECT name, hosting_mode FROM members WHERE room_id = ? AND channel_id = ? AND id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&target_member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let recipient_name: String = recipient_row
                    .as_ref()
                    .map(|r| r.get("name"))
                    .unwrap_or_default();
                let target_member_hosting_mode = recipient_row
                    .as_ref()
                    .and_then(|r| HostingMode::parse(&r.get::<String, _>("hosting_mode")))
                    .unwrap_or(HostingMode::Managed);

                let ws_row = sqlx::query(
                    "SELECT c.worktree_path, r.workspace_path
                     FROM channels c
                     JOIN rooms r ON r.id = c.room_id
                     WHERE c.room_id = ? AND c.id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let worktree_path: Option<String> = ws_row.get("worktree_path");
                let room_workspace: String = ws_row.get("workspace_path");
                let workspace_path = worktree_path
                    .filter(|p| !p.is_empty())
                    .unwrap_or(room_workspace);

                let session_runtime: Option<String> =
                    sqlx::query_scalar("SELECT runtime FROM sessions WHERE room_id = ? AND id = ?")
                        .bind(room_id)
                        .bind(&target_session_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(Some(ClaimedDeliveryRow {
                    room_id: room_id.to_string(),
                    channel_id: channel_id.to_string(),
                    message_id,
                    message_seq,
                    message_content,
                    capabilities: parse_capabilities(&caps_raw),
                    reply_to_message_seq,
                    sender_id,
                    sender_name,
                    recipient_id: target_member_id,
                    recipient_name,
                    target_member_hosting_mode,
                    workspace_path,
                    session_runtime,
                    delivery,
                }))
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;

                let cand = if excluded.is_empty() {
                    sqlx::query(
                        "SELECT d.id AS delivery_id, d.message_id, d.target_member_id, d.target_session_id
                         FROM deliveries d
                         JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         JOIN rooms r
                           ON r.id = d.room_id
                         JOIN members mb
                           ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                         WHERE d.room_id = $1
                           AND d.channel_id = $2
                           AND d.status = 'pending'
                           AND d.delivery_mode = 'push'
                           AND mb.hosting_mode = 'managed'
                           AND NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $3)
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries active
                               WHERE active.target_session_id = d.target_session_id
                                 AND active.status = 'submitting'
                                 AND NOT active.is_deleted
                           )
                         ORDER BY d.insertion_order ASC
                         LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(now)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "SELECT d.id AS delivery_id, d.message_id, d.target_member_id, d.target_session_id
                         FROM deliveries d
                         JOIN messages m
                           ON m.room_id = d.room_id AND m.channel_id = d.channel_id AND m.id = d.message_id
                         JOIN channels c
                           ON c.room_id = d.room_id AND c.id = d.channel_id
                         JOIN rooms r
                           ON r.id = d.room_id
                         JOIN members mb
                           ON mb.room_id = d.room_id AND mb.channel_id = d.channel_id AND mb.id = d.target_member_id
                         WHERE d.room_id = $1
                           AND d.channel_id = $2
                           AND d.status = 'pending'
                           AND d.delivery_mode = 'push'
                           AND mb.hosting_mode = 'managed'
                           AND NOT d.is_deleted
                           AND NOT m.is_deleted
                           AND NOT c.is_deleted
                           AND c.status = 'active'
                           AND NOT r.is_deleted
                           AND (d.next_attempt_at IS NULL OR d.next_attempt_at <= $3)
                           AND NOT (d.target_session_id = ANY($4::text[]))
                           AND NOT EXISTS (
                               SELECT 1 FROM deliveries active
                               WHERE active.target_session_id = d.target_session_id
                                 AND active.status = 'submitting'
                                 AND NOT active.is_deleted
                           )
                         ORDER BY d.insertion_order ASC
                         LIMIT 1",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(now)
                    .bind(&excluded)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                };

                let Some(cand) = cand else {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(None);
                };

                let delivery_id: String = cand.get("delivery_id");
                let message_id: String = cand.get("message_id");
                let target_member_id: String = cand.get("target_member_id");
                let target_session_id: String = cand.get("target_session_id");

                let updated = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'submitting',
                         updated_at = $1,
                         attempt_count = attempt_count + 1,
                         next_attempt_at = NULL
                     WHERE room_id = $2 AND channel_id = $3 AND id = $4
                       AND status = 'pending' AND delivery_mode = 'push' AND NOT is_deleted",
                )
                .bind(now)
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if updated != 1 {
                    tx.commit().await.map_err(map_sqlx_error)?;
                    return Ok(None);
                }

                let delivery_row = sqlx::query(
                    "SELECT id, target_member_id, target_session_id, client_message_id, status, delivery_mode, queued_at, received_at, received_item_id, received_turn_id, activation_attempted_at, note, queued_submission_id, receipt_metadata, submission_method, steered_turn_id, error, created_at, updated_at, deleted_at
                     FROM deliveries
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&delivery_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let delivery = delivery_from_pg(&delivery_row);

                let msg_row = sqlx::query(
                    "SELECT seq, publisher_id, content, capabilities, reply_to_message_id
                     FROM messages
                     WHERE room_id = $1 AND channel_id = $2 AND id = $3",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&message_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let message_seq: i64 = msg_row.get("seq");
                let sender_id: String = msg_row.get("publisher_id");
                let message_content: String = msg_row.get("content");
                let caps_raw: String = msg_row.get("capabilities");
                let reply_to_message_id: Option<String> = msg_row.get("reply_to_message_id");

                let reply_to_message_seq = if let Some(ref reply_id) = reply_to_message_id {
                    sqlx::query_scalar(
                        "SELECT seq FROM messages
                         WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(reply_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    None
                };

                let sender_name: String = sqlx::query_scalar(
                    "SELECT name FROM members WHERE room_id = $1 AND channel_id = $2 AND id = $3",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&sender_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .unwrap_or_default();

                let recipient_row = sqlx::query(
                    "SELECT name, hosting_mode FROM members WHERE room_id = $1 AND channel_id = $2 AND id = $3",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(&target_member_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let recipient_name: String = recipient_row
                    .as_ref()
                    .map(|r| r.get("name"))
                    .unwrap_or_default();
                let target_member_hosting_mode = recipient_row
                    .as_ref()
                    .and_then(|r| HostingMode::parse(&r.get::<String, _>("hosting_mode")))
                    .unwrap_or(HostingMode::Managed);

                let ws_row = sqlx::query(
                    "SELECT c.worktree_path, r.workspace_path
                     FROM channels c
                     JOIN rooms r ON r.id = c.room_id
                     WHERE c.room_id = $1 AND c.id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                let worktree_path: Option<String> = ws_row.get("worktree_path");
                let room_workspace: String = ws_row.get("workspace_path");
                let workspace_path = worktree_path
                    .filter(|p| !p.is_empty())
                    .unwrap_or(room_workspace);

                let session_runtime: Option<String> = sqlx::query_scalar(
                    "SELECT runtime FROM sessions WHERE room_id = $1 AND id = $2",
                )
                .bind(room_id)
                .bind(&target_session_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                tx.commit().await.map_err(map_sqlx_error)?;
                Ok(Some(ClaimedDeliveryRow {
                    room_id: room_id.to_string(),
                    channel_id: channel_id.to_string(),
                    message_id,
                    message_seq,
                    message_content,
                    capabilities: parse_capabilities(&caps_raw),
                    reply_to_message_seq,
                    sender_id,
                    sender_name,
                    recipient_id: target_member_id,
                    recipient_name,
                    target_member_hosting_mode,
                    workspace_path,
                    session_runtime,
                    delivery,
                }))
            }
        }
    }

    /// Lock `(room_id, channel_id)`, update the delivery status/receipt, and append the matching
    /// `room_events` row atomically inside a single transaction.
    pub async fn complete_delivery_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        delivery: &Delivery,
    ) -> Result<(), DomainError> {
        delivery.validate_submission()?;
        let event_at = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                update_delivery_sqlite_conn(&mut tx, room_id, channel_id, delivery).await?;
                append_room_event_sqlite_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "delivery",
                    &delivery.id,
                    Some(message_id),
                    event_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                update_delivery_pg_conn(&mut tx, room_id, channel_id, delivery).await?;
                append_room_event_pg_conn(
                    &mut tx,
                    room_id,
                    channel_id,
                    "delivery",
                    &delivery.id,
                    Some(message_id),
                    event_at,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
            }
        }
        Ok(())
    }

    /// Atomically defer a `submitting` delivery back to `pending` with a retry note and
    /// `next_attempt_at` timestamp, appending a `'delivery'` room event when transitioned.
    #[allow(clippy::too_many_arguments)]
    pub async fn defer_delivery_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        delivery_id: &str,
        reason: &str,
        next_attempt_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let next_str = format_ts(next_attempt_at);
                let now_str = format_ts(now);
                let affected = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'pending',
                         note = ?,
                         next_attempt_at = ?,
                         updated_at = ?
                     WHERE room_id = ?
                       AND channel_id = ?
                       AND message_id = ?
                       AND id = ?
                       AND is_deleted = 0
                       AND status = 'submitting'",
                )
                .bind(reason)
                .bind(&next_str)
                .bind(&now_str)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .bind(delivery_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if affected > 0 {
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if affected > 0 {
                    self.notify_channel_event(channel_id);
                }
                Ok(affected > 0)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let affected = sqlx::query(
                    "UPDATE deliveries
                     SET status = 'pending',
                         note = $1,
                         next_attempt_at = $2,
                         updated_at = $3
                     WHERE room_id = $4
                       AND channel_id = $5
                       AND message_id = $6
                       AND id = $7
                       AND NOT is_deleted
                       AND status = 'submitting'",
                )
                .bind(reason)
                .bind(next_attempt_at)
                .bind(now)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .bind(delivery_id)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .rows_affected();
                if affected > 0 {
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        now,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if affected > 0 {
                    self.notify_channel_event(channel_id);
                }
                Ok(affected > 0)
            }
        }
    }

    pub async fn update_delivery(
        &self,
        room_id: &str,
        channel_id: &str,
        delivery: &Delivery,
    ) -> Result<(), DomainError> {
        delivery.validate_submission()?;
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                update_delivery_sqlite_conn(&mut tx, room_id, channel_id, delivery).await?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                update_delivery_pg_conn(&mut tx, room_id, channel_id, delivery).await?;
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }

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

    /// Atomically update `note` and `updated_at` on a matching active `queued` delivery and append
    /// a `'delivery'` room event.
    ///
    /// Mirrors Python `SQLAlchemyDeliveryRepository.delivery_note`.
    pub async fn set_delivery_note_atomic(
        &self,
        session_id: &str,
        client_message_id: &str,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<bool, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let now_str = format_ts(now);
                let changed = sqlx::query(
                    "UPDATE deliveries
                     SET note = ?, updated_at = ?
                     WHERE target_session_id = ?
                       AND client_message_id = ?
                       AND status = 'queued'
                       AND is_deleted = 0
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(note)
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
                       AND status = 'queued'
                       AND NOT is_deleted",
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
                     SET note = $1, updated_at = $2
                     WHERE target_session_id = $3
                       AND client_message_id = $4
                       AND status = 'queued'
                       AND NOT is_deleted
                     RETURNING room_id, channel_id, id, message_id",
                )
                .bind(note)
                .bind(now)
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

    pub async fn count_active_deliveries(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM deliveries
                 WHERE room_id = ? AND channel_id = ? AND is_deleted = 0 AND status IN ('pending', 'submitting', 'queued')",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT COUNT(*) FROM deliveries
                 WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted AND status IN ('pending', 'submitting', 'queued')",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error),
        }
    }

    pub async fn delivery_status_counts(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<HashMap<String, i64>, DomainError> {
        let mut counts = HashMap::new();
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT status, COUNT(*) AS cnt FROM deliveries
                     WHERE room_id = ? AND channel_id = ? AND is_deleted = 0
                     GROUP BY status",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                for row in rows {
                    let status: String = row.get("status");
                    let cnt: i64 = row.get("cnt");
                    counts.insert(status, cnt);
                }
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT status, COUNT(*) AS cnt FROM deliveries
                     WHERE room_id = $1 AND channel_id = $2 AND NOT is_deleted
                     GROUP BY status",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                for row in rows {
                    let status: String = row.get("status");
                    let cnt: i64 = row.get("cnt");
                    counts.insert(status, cnt);
                }
            }
        }
        Ok(counts)
    }

    pub async fn list_channel_message_heads(
        &self,
    ) -> Result<Vec<(String, String, i64)>, DomainError> {
        let (heads, _) = self.list_channel_message_heads_summary().await?;
        Ok(heads)
    }

    pub async fn list_channel_message_heads_summary(
        &self,
    ) -> Result<(Vec<(String, String, i64)>, bool), DomainError> {
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT c.room_id AS room_id,
                            c.id AS channel_id,
                            COALESCE((
                                SELECT m.seq
                                FROM messages m
                                WHERE m.room_id = c.room_id
                                  AND m.channel_id = c.id
                                  AND m.is_deleted = 0
                                  AND NOT EXISTS (
                                      SELECT 1
                                      FROM members hm
                                      WHERE hm.room_id = c.room_id
                                        AND hm.channel_id = c.id
                                        AND hm.kind = 'human'
                                        AND hm.is_deleted = 0
                                        AND hm.id = m.publisher_id
                                  )
                                ORDER BY m.seq DESC
                                LIMIT 1
                            ), 0) AS latest_seq
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id AND r.is_deleted = 0
                     WHERE c.is_deleted = 0 AND c.status = 'active'
                     ORDER BY c.room_id ASC, c.is_default DESC, c.created_at ASC, c.id ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                let heads: Vec<(String, String, i64)> = rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id"), r.get("latest_seq")))
                    .collect();
                if heads.is_empty() {
                    return Ok((heads, false));
                }
                let has_active_agents: i64 = sqlx::query_scalar(
                    "SELECT EXISTS(
                         SELECT 1
                         FROM members m
                         INNER JOIN channels c
                           ON c.room_id = m.room_id
                          AND c.id = m.channel_id
                          AND c.is_deleted = 0
                          AND c.status = 'active'
                         INNER JOIN rooms r
                           ON r.id = c.room_id
                          AND r.is_deleted = 0
                         WHERE m.kind = 'agent'
                           AND m.is_deleted = 0
                           AND m.session_id IS NOT NULL
                           AND m.presence IN ('available', 'busy')
                     )",
                )
                .fetch_one(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok((heads, has_active_agents != 0))
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT c.room_id AS room_id,
                            c.id AS channel_id,
                            COALESCE((
                                SELECT m.seq
                                FROM messages m
                                WHERE m.room_id = c.room_id
                                  AND m.channel_id = c.id
                                  AND NOT m.is_deleted
                                  AND NOT EXISTS (
                                      SELECT 1
                                      FROM members hm
                                      WHERE hm.room_id = c.room_id
                                        AND hm.channel_id = c.id
                                        AND hm.kind = 'human'
                                        AND NOT hm.is_deleted
                                        AND hm.id = m.publisher_id
                                  )
                                ORDER BY m.seq DESC
                                LIMIT 1
                            ), 0::BIGINT) AS latest_seq
                     FROM channels c
                     INNER JOIN rooms r ON r.id = c.room_id AND NOT r.is_deleted
                     WHERE NOT c.is_deleted AND c.status = 'active'
                     ORDER BY c.room_id ASC, c.is_default DESC, c.created_at ASC, c.id ASC",
                )
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                let heads: Vec<(String, String, i64)> = rows
                    .into_iter()
                    .map(|r| (r.get("room_id"), r.get("channel_id"), r.get("latest_seq")))
                    .collect();
                if heads.is_empty() {
                    return Ok((heads, false));
                }
                let has_active_agents: bool = sqlx::query_scalar(
                    "SELECT EXISTS(
                         SELECT 1
                         FROM members m
                         INNER JOIN channels c
                           ON c.room_id = m.room_id
                          AND c.id = m.channel_id
                          AND NOT c.is_deleted
                          AND c.status = 'active'
                         INNER JOIN rooms r
                           ON r.id = c.room_id
                          AND NOT r.is_deleted
                         WHERE m.kind = 'agent'
                           AND NOT m.is_deleted
                           AND m.session_id IS NOT NULL
                           AND m.presence IN ('available', 'busy')
                     )",
                )
                .fetch_one(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok((heads, has_active_agents))
            }
        }
    }

    pub async fn cancel_unfinished_deliveries_for_channel(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<ClearedQueueDeliveries, DomainError> {
        self.cancel_unfinished_deliveries_for_channel_scoped(
            room_id, channel_id, member_id, true, now,
        )
        .await
    }

    pub async fn cancel_unfinished_deliveries_for_channel_scoped(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: Option<&str>,
        collect_codex_targets: bool,
        now: DateTime<Utc>,
    ) -> Result<ClearedQueueDeliveries, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let now_str = format_ts(now);
                let changed_rows = if let Some(mid) = member_id {
                    sqlx::query(
                        "UPDATE deliveries
                         SET is_deleted = 1, deleted_at = ?, updated_at = ?
                         WHERE room_id = ?
                           AND channel_id = ?
                           AND is_deleted = 0
                           AND status IN ('pending', 'submitting', 'queued')
                           AND message_id IN (
                               SELECT m.id FROM messages m
                               WHERE m.room_id = ? AND m.channel_id = ? AND m.is_deleted = 0
                                 AND (
                                     m.publisher_id = ?
                                     OR EXISTS (
                                         SELECT 1 FROM message_recipients mr
                                         WHERE mr.room_id = m.room_id
                                           AND mr.channel_id = m.channel_id
                                           AND mr.message_id = m.id
                                           AND mr.member_id = ?
                                     )
                                 )
                           )
                         RETURNING id, message_id",
                    )
                    .bind(&now_str)
                    .bind(&now_str)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(mid)
                    .bind(mid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "UPDATE deliveries
                         SET is_deleted = 1, deleted_at = ?, updated_at = ?
                         WHERE room_id = ?
                           AND channel_id = ?
                           AND is_deleted = 0
                           AND status IN ('pending', 'submitting', 'queued')
                         RETURNING id, message_id",
                    )
                    .bind(&now_str)
                    .bind(&now_str)
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                };

                let mut distinct_messages = HashSet::new();
                for row in &changed_rows {
                    let delivery_id: String = row.get("id");
                    let msg_id: String = row.get("message_id");
                    distinct_messages.insert(msg_id.clone());
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &delivery_id,
                        Some(&msg_id),
                        now,
                    )
                    .await?;
                }

                let codex_targets: Vec<(String, Option<String>)> = if collect_codex_targets {
                    let target_rows = if let Some(mid) = member_id {
                        sqlx::query(
                            "SELECT target_session_id, queued_submission_id
                             FROM deliveries
                             WHERE room_id = ?
                               AND channel_id = ?
                               AND is_deleted = 1
                               AND status IN ('submitting', 'queued')
                               AND submission_method IS NOT 'steer'
                               AND message_id IN (
                                   SELECT m.id FROM messages m
                                   WHERE m.room_id = ? AND m.channel_id = ? AND m.is_deleted = 0
                                     AND (
                                         m.publisher_id = ?
                                         OR EXISTS (
                                             SELECT 1 FROM message_recipients mr
                                             WHERE mr.room_id = m.room_id
                                               AND mr.channel_id = m.channel_id
                                               AND mr.message_id = m.id
                                               AND mr.member_id = ?
                                         )
                                     )
                               )",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(mid)
                        .bind(mid)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                    } else {
                        sqlx::query(
                            "SELECT target_session_id, queued_submission_id
                             FROM deliveries
                             WHERE room_id = ?
                               AND channel_id = ?
                               AND is_deleted = 1
                               AND status IN ('submitting', 'queued')
                               AND submission_method IS NOT 'steer'",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                    };
                    target_rows
                        .iter()
                        .map(|r| (r.get("target_session_id"), r.get("queued_submission_id")))
                        .collect()
                } else {
                    Vec::new()
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed_rows.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(ClearedQueueDeliveries {
                    removed_messages: distinct_messages.len() as u64,
                    cleared_deliveries: changed_rows.len() as u64,
                    codex_targets,
                })
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let changed_rows = if let Some(mid) = member_id {
                    sqlx::query(
                        "UPDATE deliveries
                         SET is_deleted = true, deleted_at = $1, updated_at = $1
                         WHERE room_id = $2
                           AND channel_id = $3
                           AND NOT is_deleted
                           AND status IN ('pending', 'submitting', 'queued')
                           AND message_id IN (
                               SELECT m.id FROM messages m
                               WHERE m.room_id = $2 AND m.channel_id = $3 AND NOT m.is_deleted
                                 AND (
                                     m.publisher_id = $4
                                     OR EXISTS (
                                         SELECT 1 FROM message_recipients mr
                                         WHERE mr.room_id = m.room_id
                                           AND mr.channel_id = m.channel_id
                                           AND mr.message_id = m.id
                                           AND mr.member_id = $4
                                     )
                                 )
                           )
                         RETURNING id, message_id",
                    )
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(mid)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                } else {
                    sqlx::query(
                        "UPDATE deliveries
                         SET is_deleted = true, deleted_at = $1, updated_at = $1
                         WHERE room_id = $2
                           AND channel_id = $3
                           AND NOT is_deleted
                           AND status IN ('pending', 'submitting', 'queued')
                         RETURNING id, message_id",
                    )
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                };

                let mut distinct_messages = HashSet::new();
                for row in &changed_rows {
                    let delivery_id: String = row.get("id");
                    let msg_id: String = row.get("message_id");
                    distinct_messages.insert(msg_id.clone());
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        &delivery_id,
                        Some(&msg_id),
                        now,
                    )
                    .await?;
                }

                let codex_targets: Vec<(String, Option<String>)> = if collect_codex_targets {
                    let target_rows = if let Some(mid) = member_id {
                        sqlx::query(
                            "SELECT target_session_id, queued_submission_id
                             FROM deliveries
                             WHERE room_id = $1
                               AND channel_id = $2
                               AND is_deleted
                               AND status IN ('submitting', 'queued')
                               AND submission_method IS DISTINCT FROM 'steer'
                               AND message_id IN (
                                   SELECT m.id FROM messages m
                                   WHERE m.room_id = $1 AND m.channel_id = $2 AND NOT m.is_deleted
                                     AND (
                                         m.publisher_id = $3
                                         OR EXISTS (
                                             SELECT 1 FROM message_recipients mr
                                             WHERE mr.room_id = m.room_id
                                               AND mr.channel_id = m.channel_id
                                               AND mr.message_id = m.id
                                               AND mr.member_id = $3
                                         )
                                     )
                               )",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .bind(mid)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                    } else {
                        sqlx::query(
                            "SELECT target_session_id, queued_submission_id
                             FROM deliveries
                             WHERE room_id = $1
                               AND channel_id = $2
                               AND is_deleted
                               AND status IN ('submitting', 'queued')
                               AND submission_method IS DISTINCT FROM 'steer'",
                        )
                        .bind(room_id)
                        .bind(channel_id)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(map_sqlx_error)?
                    };
                    target_rows
                        .iter()
                        .map(|r| (r.get("target_session_id"), r.get("queued_submission_id")))
                        .collect()
                } else {
                    Vec::new()
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed_rows.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(ClearedQueueDeliveries {
                    removed_messages: distinct_messages.len() as u64,
                    cleared_deliveries: changed_rows.len() as u64,
                    codex_targets,
                })
            }
        }
    }

    pub async fn cancel_unfinished_deliveries_for_message(
        &self,
        room_id: &str,
        channel_id: &str,
        message_id: &str,
        at: DateTime<Utc>,
    ) -> Result<u64, DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM messages WHERE room_id = ? AND channel_id = ? AND id = ? AND is_deleted = 0 LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if exists.is_none() {
                    return Err(DomainError::not_found("message_not_found", "消息不存在"));
                }
                let changed_ids: Vec<String> = sqlx::query_scalar(
                    "UPDATE deliveries SET is_deleted = 1, deleted_at = ?, updated_at = ?
                     WHERE room_id = ? AND channel_id = ? AND message_id = ? AND is_deleted = 0 AND status IN ('pending', 'submitting', 'queued')
                     RETURNING id",
                )
                .bind(format_ts(at))
                .bind(format_ts(at))
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for delivery_id in &changed_ids {
                    append_room_event_sqlite_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed_ids.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(changed_ids.len() as u64)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;
                let exists: Option<i64> = sqlx::query_scalar(
                    "SELECT 1::bigint FROM messages WHERE room_id = $1 AND channel_id = $2 AND id = $3 AND NOT is_deleted LIMIT 1",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                if exists.is_none() {
                    return Err(DomainError::not_found("message_not_found", "消息不存在"));
                }
                let changed_ids: Vec<String> = sqlx::query_scalar(
                    "UPDATE deliveries SET is_deleted = true, deleted_at = $1, updated_at = $1
                     WHERE room_id = $2 AND channel_id = $3 AND message_id = $4 AND NOT is_deleted AND status IN ('pending', 'submitting', 'queued')
                     RETURNING id",
                )
                .bind(at)
                .bind(room_id)
                .bind(channel_id)
                .bind(message_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;
                for delivery_id in &changed_ids {
                    append_room_event_pg_conn(
                        &mut tx,
                        room_id,
                        channel_id,
                        "delivery",
                        delivery_id,
                        Some(message_id),
                        at,
                    )
                    .await?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
                if !changed_ids.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(changed_ids.len() as u64)
            }
        }
    }

    // -------------------- Room Events --------------------

    pub async fn append_room_event(
        &self,
        room_id: &str,
        channel_id: &str,
        kind: &str,
        entity_id: &str,
        message_id: Option<&str>,
    ) -> Result<i64, DomainError> {
        let now = Utc::now();
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let id = append_room_event_sqlite_conn(
                    &mut tx, room_id, channel_id, kind, entity_id, message_id, now,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(id)
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                let id = append_room_event_pg_conn(
                    &mut tx, room_id, channel_id, kind, entity_id, message_id, now,
                )
                .await?;
                tx.commit().await.map_err(map_sqlx_error)?;
                self.notify_channel_event(channel_id);
                Ok(id)
            }
        }
    }

    pub async fn list_room_events_after(
        &self,
        room_id: &str,
        channel_id: &str,
        after_event_id: i64,
        limit: i64,
    ) -> Result<Vec<RoomEvent>, DomainError> {
        let bounded = limit.clamp(1, 201);
        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let rows = sqlx::query(
                    "SELECT event_id, room_id, channel_id, kind, entity_id, message_id, created_at
                     FROM room_events WHERE room_id = ? AND channel_id = ? AND event_id > ?
                     ORDER BY event_id ASC LIMIT ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(after_event_id)
                .bind(bounded)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .iter()
                    .map(|r| RoomEvent {
                        event_id: r.get("event_id"),
                        room_id: r.get("room_id"),
                        channel_id: r.get("channel_id"),
                        kind: r.get("kind"),
                        entity_id: r.get("entity_id"),
                        message_id: r.get("message_id"),
                        created_at: parse_ts(&r.get::<String, _>("created_at")),
                    })
                    .collect())
            }
            PoolRef::Postgres(p) => {
                let rows = sqlx::query(
                    "SELECT event_id, room_id, channel_id, kind, entity_id, message_id, created_at
                     FROM room_events WHERE room_id = $1 AND channel_id = $2 AND event_id > $3
                     ORDER BY event_id ASC LIMIT $4",
                )
                .bind(room_id)
                .bind(channel_id)
                .bind(after_event_id)
                .bind(bounded)
                .fetch_all(p)
                .await
                .map_err(map_sqlx_error)?;
                Ok(rows
                    .iter()
                    .map(|r| RoomEvent {
                        event_id: r.get("event_id"),
                        room_id: r.get("room_id"),
                        channel_id: r.get("channel_id"),
                        kind: r.get("kind"),
                        entity_id: r.get("entity_id"),
                        message_id: r.get("message_id"),
                        created_at: r.get("created_at"),
                    })
                    .collect())
            }
        }
    }

    pub async fn latest_event_id(
        &self,
        room_id: &str,
        channel_id: &str,
    ) -> Result<i64, DomainError> {
        let max_id: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT MAX(event_id) FROM room_events WHERE room_id = ? AND channel_id = ?",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT MAX(event_id) FROM room_events WHERE room_id = $1 AND channel_id = $2",
            )
            .bind(room_id)
            .bind(channel_id)
            .fetch_one(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(max_id.unwrap_or(0))
    }

    pub async fn has_clear_event_after(
        &self,
        room_id: &str,
        channel_id: &str,
        after_event_id: i64,
    ) -> Result<bool, DomainError> {
        let exists: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT 1 FROM room_events
                 WHERE room_id = ? AND channel_id = ? AND kind = 'clear' AND event_id > ?
                 LIMIT 1",
            )
            .bind(room_id)
            .bind(channel_id)
            .bind(after_event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT 1::BIGINT FROM room_events
                 WHERE room_id = $1 AND channel_id = $2 AND kind = 'clear' AND event_id > $3
                 LIMIT 1",
            )
            .bind(room_id)
            .bind(channel_id)
            .bind(after_event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(exists.is_some())
    }

    pub async fn room_event_exists(
        &self,
        room_id: &str,
        event_id: i64,
    ) -> Result<bool, DomainError> {
        let exists: Option<i64> = match self.read_pool() {
            PoolRef::Sqlite(p) => sqlx::query_scalar(
                "SELECT 1 FROM room_events WHERE room_id = ? AND event_id = ? LIMIT 1",
            )
            .bind(room_id)
            .bind(event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
            PoolRef::Postgres(p) => sqlx::query_scalar(
                "SELECT 1::BIGINT FROM room_events WHERE room_id = $1 AND event_id = $2 LIMIT 1",
            )
            .bind(room_id)
            .bind(event_id)
            .fetch_optional(p)
            .await
            .map_err(map_sqlx_error)?,
        };
        Ok(exists.is_some())
    }

    // -------------------- Member Inbox (External / Pull Delivery) --------------------

    /// List pull-mode inbox deliveries for a specific channel member ordered chronologically
    /// (`m.seq ASC`), anchored to a channel `event_id` read prior to scanning rows so callers
    /// implementing two-phase `pull -> ws(after_event_id)` never miss concurrent arrivals.
    pub async fn list_member_inbox(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        limit: i64,
        include_acked: bool,
    ) -> Result<MemberInboxPage, DomainError> {
        let bounded = limit.clamp(1, 200);
        let fetch_limit = bounded + 1;
        let status_clause = if include_acked {
            "d.status IN ('queued', 'received')"
        } else {
            "d.status = 'queued'"
        };

        match self.read_pool() {
            PoolRef::Sqlite(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let event_id: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(event_id), 0)
                     FROM room_events
                     WHERE room_id = ? AND channel_id = ?",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;

                let sql = format!(
                    "SELECT d.id AS delivery_id,
                            d.status AS delivery_status,
                            d.delivery_mode AS delivery_mode,
                            d.created_at AS delivery_created_at,
                            d.received_at AS delivery_received_at,
                            m.id,
                            m.publisher_id,
                            m.reply_to_message_id,
                            m.seq,
                            m.publication_id,
                            m.content,
                            m.capabilities,
                            m.created_at
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id
                      AND m.channel_id = d.channel_id
                      AND m.id = d.message_id
                     WHERE d.room_id = ?
                       AND d.channel_id = ?
                       AND d.target_member_id = ?
                       AND d.delivery_mode = 'pull'
                       AND d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND {status_clause}
                     ORDER BY m.seq ASC, d.rowid ASC
                     LIMIT ?"
                );
                let mut rows = sqlx::query(&sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .bind(fetch_limit)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;
                let has_more = rows.len() > bounded as usize;
                if has_more {
                    rows.truncate(bounded as usize);
                }
                let row_refs: Vec<&SqliteRow> = rows.iter().collect();
                let messages =
                    hydrate_messages_sqlite_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                let mut items = Vec::with_capacity(rows.len());
                for (row, message) in rows.iter().zip(messages) {
                    let delivery_id: String = row.get("delivery_id");
                    let status_raw: String = row.get("delivery_status");
                    let mode_raw: String = row.get("delivery_mode");
                    let created_raw: String = row.get("delivery_created_at");
                    let received_at = row
                        .get::<Option<String>, _>("delivery_received_at")
                        .map(|s| parse_ts(&s));
                    items.push(InboxItem {
                        delivery_id,
                        status: DeliveryStatus::parse(&status_raw)
                            .unwrap_or(DeliveryStatus::Queued),
                        delivery_mode: DeliveryMode::parse(&mode_raw).unwrap_or(DeliveryMode::Pull),
                        created_at: parse_ts(&created_raw),
                        received_at,
                        message,
                    });
                }
                Ok(MemberInboxPage {
                    event_id,
                    items,
                    has_more,
                })
            }
            PoolRef::Postgres(p) => {
                let mut conn = p.acquire().await.map_err(map_sqlx_error)?;
                let event_id: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(event_id), 0)
                     FROM room_events
                     WHERE room_id = $1 AND channel_id = $2",
                )
                .bind(room_id)
                .bind(channel_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(map_sqlx_error)?;

                let sql = format!(
                    "SELECT d.id AS delivery_id,
                            d.status AS delivery_status,
                            d.delivery_mode AS delivery_mode,
                            d.created_at AS delivery_created_at,
                            d.received_at AS delivery_received_at,
                            m.id,
                            m.publisher_id,
                            m.reply_to_message_id,
                            m.seq,
                            m.publication_id,
                            m.content,
                            m.capabilities,
                            m.created_at
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id
                      AND m.channel_id = d.channel_id
                      AND m.id = d.message_id
                     WHERE d.room_id = $1
                       AND d.channel_id = $2
                       AND d.target_member_id = $3
                       AND d.delivery_mode = 'pull'
                       AND NOT d.is_deleted
                       AND NOT m.is_deleted
                       AND {status_clause}
                     ORDER BY m.seq ASC, d.insertion_order ASC
                     LIMIT $4"
                );
                let mut rows = sqlx::query(&sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id)
                    .bind(fetch_limit)
                    .fetch_all(&mut *conn)
                    .await
                    .map_err(map_sqlx_error)?;
                let has_more = rows.len() > bounded as usize;
                if has_more {
                    rows.truncate(bounded as usize);
                }
                let row_refs: Vec<&PgRow> = rows.iter().collect();
                let messages =
                    hydrate_messages_pg_conn(&mut conn, room_id, channel_id, &row_refs).await?;
                let mut items = Vec::with_capacity(rows.len());
                for (row, message) in rows.iter().zip(messages) {
                    let delivery_id: String = row.get("delivery_id");
                    let status_raw: String = row.get("delivery_status");
                    let mode_raw: String = row.get("delivery_mode");
                    let created_at: DateTime<Utc> = row.get("delivery_created_at");
                    let received_at: Option<DateTime<Utc>> = row.get("delivery_received_at");
                    items.push(InboxItem {
                        delivery_id,
                        status: DeliveryStatus::parse(&status_raw)
                            .unwrap_or(DeliveryStatus::Queued),
                        delivery_mode: DeliveryMode::parse(&mode_raw).unwrap_or(DeliveryMode::Pull),
                        created_at,
                        received_at,
                        message,
                    });
                }
                Ok(MemberInboxPage {
                    event_id,
                    items,
                    has_more,
                })
            }
        }
    }

    /// Atomically and idempotently acknowledge pull-mode (`delivery_mode = 'pull' AND status = 'queued'`)
    /// inbox deliveries for `member_id` matching `delivery_ids` and/or `up_to_seq`, transitioning
    /// them to `received` and appending `'delivery'` room events.
    pub async fn ack_member_inbox_atomic(
        &self,
        room_id: &str,
        channel_id: &str,
        member_id: &str,
        delivery_ids: &[String],
        up_to_seq: Option<i64>,
        now: DateTime<Utc>,
    ) -> Result<AckMemberInboxResult, DomainError> {
        let mut cleaned_ids = Vec::new();
        let mut seen = HashSet::new();
        for raw in delivery_ids {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                cleaned_ids.push(trimmed.to_string());
            }
        }
        if cleaned_ids.is_empty() && up_to_seq.is_none() {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        if up_to_seq.is_some_and(|seq| seq < 1) {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }

        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                require_active_channel_sqlite_conn(&mut tx, room_id, channel_id).await?;

                let mut selector_parts = Vec::new();
                if !cleaned_ids.is_empty() {
                    selector_parts.push(format!(
                        "d.id IN ({})",
                        sqlite_placeholders(cleaned_ids.len())
                    ));
                }
                if up_to_seq.is_some() {
                    selector_parts.push("m.seq <= ?".to_string());
                }
                let selector = selector_parts.join(" OR ");
                let select_sql = format!(
                    "SELECT d.id, d.message_id
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id
                      AND m.channel_id = d.channel_id
                      AND m.id = d.message_id
                     WHERE d.room_id = ?
                       AND d.channel_id = ?
                       AND d.target_member_id = ?
                       AND d.delivery_mode = 'pull'
                       AND d.status = 'queued'
                       AND d.is_deleted = 0
                       AND m.is_deleted = 0
                       AND ({selector})
                     ORDER BY m.seq ASC, d.rowid ASC"
                );
                let mut q = sqlx::query(&select_sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id);
                for did in &cleaned_ids {
                    q = q.bind(did);
                }
                if let Some(seq) = up_to_seq {
                    q = q.bind(seq);
                }
                let rows = q.fetch_all(&mut *tx).await.map_err(map_sqlx_error)?;

                let now_str = format_ts(now);
                let mut acked_ids = Vec::with_capacity(rows.len());
                let mut last_event_id: Option<i64> = None;
                for row in &rows {
                    let did: String = row.get("id");
                    let mid: String = row.get("message_id");
                    let updated = sqlx::query(
                        "UPDATE deliveries
                         SET status = 'received',
                             received_at = ?,
                             updated_at = ?
                         WHERE room_id = ?
                           AND channel_id = ?
                           AND id = ?
                           AND delivery_mode = 'pull'
                           AND status = 'queued'
                           AND is_deleted = 0",
                    )
                    .bind(&now_str)
                    .bind(&now_str)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&did)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    .rows_affected();
                    if updated == 1 {
                        let ev_id = append_room_event_sqlite_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            "delivery",
                            &did,
                            Some(&mid),
                            now,
                        )
                        .await?;
                        last_event_id = Some(ev_id);
                        acked_ids.push(did);
                    }
                }

                let event_id = match last_event_id {
                    Some(ev_id) => ev_id,
                    None => sqlx::query_scalar(
                        "SELECT COALESCE(MAX(event_id), 0)
                         FROM room_events
                         WHERE room_id = ? AND channel_id = ?",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?,
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                if !acked_ids.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(AckMemberInboxResult {
                    acked_count: acked_ids.len(),
                    delivery_ids: acked_ids,
                    event_id,
                })
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, room_id, channel_id).await?;
                require_active_channel_pg_conn(&mut tx, room_id, channel_id).await?;

                let mut next_idx = 4usize;
                let mut next_param = || {
                    let p = format!("${next_idx}");
                    next_idx += 1;
                    p
                };
                let mut selector_parts = Vec::new();
                if !cleaned_ids.is_empty() {
                    let ids_param = next_param();
                    selector_parts.push(format!("d.id = ANY({ids_param}::text[])"));
                }
                if up_to_seq.is_some() {
                    let seq_param = next_param();
                    selector_parts.push(format!("m.seq <= {seq_param}"));
                }
                let selector = selector_parts.join(" OR ");
                let select_sql = format!(
                    "SELECT d.id, d.message_id
                     FROM deliveries d
                     INNER JOIN messages m
                       ON m.room_id = d.room_id
                      AND m.channel_id = d.channel_id
                      AND m.id = d.message_id
                     WHERE d.room_id = $1
                       AND d.channel_id = $2
                       AND d.target_member_id = $3
                       AND d.delivery_mode = 'pull'
                       AND d.status = 'queued'
                       AND NOT d.is_deleted
                       AND NOT m.is_deleted
                       AND ({selector})
                     ORDER BY m.seq ASC, d.insertion_order ASC"
                );
                let mut q = sqlx::query(&select_sql)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(member_id);
                if !cleaned_ids.is_empty() {
                    q = q.bind(&cleaned_ids);
                }
                if let Some(seq) = up_to_seq {
                    q = q.bind(seq);
                }
                let rows = q.fetch_all(&mut *tx).await.map_err(map_sqlx_error)?;

                let mut acked_ids = Vec::with_capacity(rows.len());
                let mut last_event_id: Option<i64> = None;
                for row in &rows {
                    let did: String = row.get("id");
                    let mid: String = row.get("message_id");
                    let updated = sqlx::query(
                        "UPDATE deliveries
                         SET status = 'received',
                             received_at = $1,
                             updated_at = $1
                         WHERE room_id = $2
                           AND channel_id = $3
                           AND id = $4
                           AND delivery_mode = 'pull'
                           AND status = 'queued'
                           AND NOT is_deleted",
                    )
                    .bind(now)
                    .bind(room_id)
                    .bind(channel_id)
                    .bind(&did)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?
                    .rows_affected();
                    if updated == 1 {
                        let ev_id = append_room_event_pg_conn(
                            &mut tx,
                            room_id,
                            channel_id,
                            "delivery",
                            &did,
                            Some(&mid),
                            now,
                        )
                        .await?;
                        last_event_id = Some(ev_id);
                        acked_ids.push(did);
                    }
                }

                let event_id = match last_event_id {
                    Some(ev_id) => ev_id,
                    None => sqlx::query_scalar(
                        "SELECT COALESCE(MAX(event_id), 0)
                         FROM room_events
                         WHERE room_id = $1 AND channel_id = $2",
                    )
                    .bind(room_id)
                    .bind(channel_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?,
                };

                tx.commit().await.map_err(map_sqlx_error)?;
                if !acked_ids.is_empty() {
                    self.notify_channel_event(channel_id);
                }
                Ok(AckMemberInboxResult {
                    acked_count: acked_ids.len(),
                    delivery_ids: acked_ids,
                    event_id,
                })
            }
        }
    }

    // -------------------- Member Context Queries --------------------

    pub async fn record_context_query(
        &self,
        query: &MemberContextQuery,
    ) -> Result<(), DomainError> {
        match &self.pool {
            DbPool::Sqlite(p) => {
                let mut tx = begin_sqlite_write(p).await?;
                let provided = format_ts(query.provided_at);
                sqlx::query(
                    "INSERT INTO member_context_queries (id, room_id, channel_id, member_id, message_id, keyword, before_seq, after_seq, page_limit, provided_at, created_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&query.id)
                .bind(&query.room_id)
                .bind(&query.channel_id)
                .bind(&query.member_id)
                .bind(&query.message_id)
                .bind(&query.keyword)
                .bind(query.before_seq)
                .bind(query.after_seq)
                .bind(query.page_limit.clamp(1, 200))
                .bind(&provided)
                .bind(&provided)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                for (pos, mid) in query.message_ids.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO member_context_messages (room_id, query_id, message_id, position, channel_id, created_at)
                         VALUES (?, ?, ?, ?, ?, ?)",
                    )
                    .bind(&query.room_id)
                    .bind(&query.id)
                    .bind(mid)
                    .bind(pos as i64)
                    .bind(&query.channel_id)
                    .bind(&provided)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
            }
            DbPool::Postgres(p) => {
                let mut tx = begin_pg_write(p).await?;
                lock_channel_pg(&mut tx, &query.room_id, &query.channel_id).await?;
                sqlx::query(
                    "INSERT INTO member_context_queries (id, room_id, channel_id, member_id, message_id, keyword, before_seq, after_seq, page_limit, provided_at, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)",
                )
                .bind(&query.id)
                .bind(&query.room_id)
                .bind(&query.channel_id)
                .bind(&query.member_id)
                .bind(&query.message_id)
                .bind(&query.keyword)
                .bind(query.before_seq)
                .bind(query.after_seq)
                .bind(query.page_limit.clamp(1, 200) as i32)
                .bind(query.provided_at)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

                for (pos, mid) in query.message_ids.iter().enumerate() {
                    sqlx::query(
                        "INSERT INTO member_context_messages (room_id, query_id, message_id, position, channel_id, created_at)
                         VALUES ($1, $2, $3, $4, $5, $6)",
                    )
                    .bind(&query.room_id)
                    .bind(&query.id)
                    .bind(mid)
                    .bind(pos as i32)
                    .bind(&query.channel_id)
                    .bind(query.provided_at)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                }
                tx.commit().await.map_err(map_sqlx_error)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
enum BindValue {
    Text(String),
    I64(i64),
}

#[derive(Clone)]
enum PgBind {
    Text(String),
    I64(i64),
    Ts(DateTime<Utc>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{migrate_sqlite, open_sqlite_pool};
    use conflua_domain::models::{
        Channel, ChannelStatus, Member, MemberKind, Presence, Room, Session, WorkspaceKind,
    };
    use tempfile::tempdir;

    #[tokio::test]
    async fn cancel_unfinished_deliveries_for_channel_scopes_by_member_and_records_events() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("queue_clear.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: "/tmp/ws".into(),
                raw_workspace_path: "/tmp/ws".into(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "general".into(),
                description: String::new(),
                working_path: "/tmp/ws".into(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();

        for (sid, mid, name) in [("s1", "a1", "Alpha"), ("s2", "a2", "Beta")] {
            storage
                .upsert_session(
                    "r1",
                    &Session {
                        id: sid.into(),
                        name: name.into(),
                        provider: "codex".into(),
                        runtime: "codex".into(),
                        model: None,
                        reasoning_effort: None,
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: true,
                    },
                )
                .await
                .unwrap();
            storage
                .insert_member(
                    "r1",
                    "c1",
                    &Member {
                        id: mid.into(),
                        kind: MemberKind::Agent,
                        session_id: Some(sid.into()),
                        group_id: None,
                        name: name.into(),
                        initials: "AB".into(),
                        presence: Presence::Available,
                        activity: "idle".into(),
                        activity_source: "codex".into(),
                        observed_at: Some(now),
                        deleted_at: None,
                        hosting_mode: conflua_domain::models::HostingMode::Managed,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
        }
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "user".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let make_delivery = |id: &str, mid: &str, sid: &str, status: DeliveryStatus| Delivery {
            id: id.into(),
            target_member_id: mid.into(),
            target_session_id: sid.into(),
            client_message_id: format!("cid-{id}"),
            status,
            updated_at: now,
            deleted_at: None,
            queued_at: (status == DeliveryStatus::Queued).then_some(now),
            received_at: (status == DeliveryStatus::Received).then_some(now),
            received_item_id: (status == DeliveryStatus::Received).then(|| "item-1".into()),
            received_turn_id: (status == DeliveryStatus::Received).then(|| "turn-1".into()),
            activation_attempted_at: None,
            note: None,
            queued_submission_id: (status == DeliveryStatus::Queued).then(|| format!("sub-{id}")),
            receipt: None,
            error: None,
            submission_method: (status == DeliveryStatus::Queued)
                .then_some(SubmissionMethod::Queue),
            steered_turn_id: None,
            delivery_mode: conflua_domain::models::DeliveryMode::Push,
        };

        // Message 1: u1 -> a1 (queued) and a2 (pending)
        let m1 = Message {
            id: "m1".into(),
            publication_id: Some("p1".into()),
            seq: 1,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "msg 1".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into(), "a2".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into(), "a2".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![
                make_delivery("d1", "a1", "s1", DeliveryStatus::Queued),
                make_delivery("d2", "a2", "s2", DeliveryStatus::Pending),
            ],
        };
        // Message 2: a2 -> a1 (pending) + already received delivery shouldn't be deleted
        let m2 = Message {
            id: "m2".into(),
            publication_id: Some("p2".into()),
            seq: 2,
            sender_id: "a2".into(),
            sender_name: "Beta".into(),
            content: "msg 2".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![make_delivery("d3", "a1", "s1", DeliveryStatus::Pending)],
        };
        // Message 3: u1 -> a2 (received only)
        let m3 = Message {
            id: "m3".into(),
            publication_id: Some("p3".into()),
            seq: 3,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "msg 3".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a2".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a2".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![make_delivery("d4", "a2", "s2", DeliveryStatus::Received)],
        };
        storage.insert_message("r1", "c1", &m1).await.unwrap();
        storage.insert_message("r1", "c1", &m2).await.unwrap();
        storage.insert_message("r1", "c1", &m3).await.unwrap();

        // Clear scoped to u1: matches m1 (sender=u1, 2 deliveries -> 1 distinct message)
        // and leaves m2 (a2->a1) active and m3 (received) untouched!
        let out_u1 = storage
            .cancel_unfinished_deliveries_for_channel("r1", "c1", Some("u1"), now)
            .await
            .unwrap();
        assert_eq!(out_u1.removed_messages, 1);
        assert_eq!(out_u1.cleared_deliveries, 2);
        assert_eq!(
            out_u1.codex_targets,
            vec![("s1".into(), Some("sub-d1".into()))]
        );
        assert_eq!(
            storage.count_active_deliveries("r1", "c1").await.unwrap(),
            1
        );

        // Clear remaining channel queue without member filter -> clears m2's pending delivery
        let out_all = storage
            .cancel_unfinished_deliveries_for_channel("r1", "c1", None, now)
            .await
            .unwrap();
        assert_eq!(out_all.removed_messages, 1);
        assert_eq!(out_all.cleared_deliveries, 1);
        assert_eq!(
            storage.count_active_deliveries("r1", "c1").await.unwrap(),
            0
        );
        // Received delivery on m3 remains intact
        let loaded_m3 = storage
            .find_message("r1", "c1", "m3")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded_m3.deliveries[0].status, DeliveryStatus::Received);
        assert!(loaded_m3.deliveries[0].deleted_at.is_none());
        // Delivery events were appended
        let events = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap();
        assert_eq!(events.iter().filter(|e| e.kind == "delivery").count(), 3);
    }

    #[tokio::test]
    async fn interrupt_submitting_deliveries_transitions_to_unknown_and_records_events() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("recover-submitting.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "R".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();
        for sid in ["s1", "s2"] {
            storage
                .upsert_session(
                    "r1",
                    &Session {
                        id: sid.into(),
                        name: sid.into(),
                        provider: "codex".into(),
                        runtime: "codex".into(),
                        model: None,
                        reasoning_effort: None,
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: true,
                    },
                )
                .await
                .unwrap();
        }
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        for (mid, sid) in [("a1", "s1"), ("a2", "s2")] {
            storage
                .insert_member(
                    "r1",
                    "c1",
                    &Member {
                        id: mid.into(),
                        kind: MemberKind::Agent,
                        session_id: Some(sid.into()),
                        group_id: None,
                        name: mid.into(),
                        initials: mid.into(),
                        presence: Presence::Available,
                        activity: "idle".into(),
                        activity_source: "codex".into(),
                        observed_at: Some(now),
                        deleted_at: None,
                        hosting_mode: conflua_domain::models::HostingMode::Managed,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
        }

        let mk_delivery = |id: &str, mid: &str, sid: &str, st: DeliveryStatus| Delivery {
            id: id.into(),
            target_member_id: mid.into(),
            target_session_id: sid.into(),
            client_message_id: format!("cm-{id}"),
            status: st,
            updated_at: now,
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
            submission_method: None,
            steered_turn_id: None,
            delivery_mode: conflua_domain::models::DeliveryMode::Push,
        };
        let m1 = Message {
            id: "m1".into(),
            publication_id: Some("p1".into()),
            seq: 1,
            sender_id: "u1".into(),
            sender_name: "用户".into(),
            content: "msg 1".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into(), "a2".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into(), "a2".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![
                mk_delivery("d-sub", "a1", "s1", DeliveryStatus::Submitting),
                mk_delivery("d-pend", "a2", "s2", DeliveryStatus::Pending),
            ],
        };
        storage.insert_message("r1", "c1", &m1).await.unwrap();

        let recovered = storage
            .interrupt_submitting_deliveries(Utc::now())
            .await
            .unwrap();
        assert_eq!(
            recovered,
            vec![("r1".into(), "c1".into(), "d-sub".into(), "m1".into())]
        );

        let loaded = storage
            .find_message("r1", "c1", "m1")
            .await
            .unwrap()
            .unwrap();
        let d_sub = loaded.deliveries.iter().find(|d| d.id == "d-sub").unwrap();
        let d_pend = loaded.deliveries.iter().find(|d| d.id == "d-pend").unwrap();
        assert_eq!(d_sub.status, DeliveryStatus::Unknown);
        assert_eq!(d_sub.error.as_deref(), Some(INTERRUPTED_SUBMISSION_ERROR));
        assert_eq!(d_pend.status, DeliveryStatus::Pending);

        let events = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap();
        assert!(events.iter().any(|e| e.kind == "delivery"
            && e.entity_id == "d-sub"
            && e.message_id.as_deref() == Some("m1")));

        // Second call is a no-op
        assert!(storage
            .interrupt_submitting_deliveries(Utc::now())
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn select_around_message_window_centers_on_target_seq_with_exact_flags() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("around-seq.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "R".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        for seq in 1..=10 {
            let mut m = Message {
                id: format!("m{seq}"),
                publication_id: Some(format!("p{seq}")),
                seq: 0,
                sender_id: "u1".into(),
                sender_name: "用户".into(),
                content: format!("msg-{seq}"),
                capabilities: vec![],
                mentioned_member_ids: vec![],
                mentioned_group_ids: vec![],
                group_mentions: vec![],
                recipient_ids: vec![],
                reply_to_message_id: None,
                created_at: now,
                deliveries: vec![],
            };
            storage
                .publish_message_atomic("r1", "c1", &mut m)
                .await
                .unwrap();
        }

        // Middle: around_seq=5, limit=5 -> older_quota=3 (3,4,5), newer_quota=2 (6,7)
        let mid = storage
            .select_around_message_window(
                "r1",
                "c1",
                5,
                &MessageFilter {
                    limit: 5,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let seqs: Vec<i64> = mid.messages.iter().map(|m| m.seq).collect();
        assert_eq!(seqs, vec![3, 4, 5, 6, 7]);
        assert!(mid.has_more);
        assert!(mid.has_newer);

        // Near start: around_seq=1, limit=4 -> takes [1, 2, 3, 4], has_more=false, has_newer=true
        let start = storage
            .select_around_message_window(
                "r1",
                "c1",
                1,
                &MessageFilter {
                    limit: 4,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(
            start.messages.iter().map(|m| m.seq).collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        assert!(!start.has_more);
        assert!(start.has_newer);

        // Near end: around_seq=10, limit=4 -> takes [7, 8, 9, 10], has_more=true, has_newer=false
        let end = storage
            .select_around_message_window(
                "r1",
                "c1",
                10,
                &MessageFilter {
                    limit: 4,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(
            end.messages.iter().map(|m| m.seq).collect::<Vec<_>>(),
            vec![7, 8, 9, 10]
        );
        assert!(end.has_more);
        assert!(!end.has_newer);
    }

    #[tokio::test]
    async fn phase3_search_filter_updates_delete_publication_and_queue_pagination() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("phase3_storage.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let base_ts = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(base_ts),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(base_ts),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_member_group(&conflua_domain::models::MemberGroup {
                id: "g1".into(),
                room_id: "r1".into(),
                channel_id: "c1".into(),
                name: "Backend".into(),
                parent_group_id: None,
                deleted_at: None,
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "s1".into(),
                    name: "s1".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(base_ts),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "s2".into(),
                    name: "s2".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(base_ts),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "Alice".into(),
                    initials: "A".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(base_ts),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("s1".into()),
                    group_id: None,
                    name: "Bot1".into(),
                    initials: "B1".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: Some(base_ts),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a2".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("s2".into()),
                    group_id: None,
                    name: "Bot2".into(),
                    initials: "B2".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: Some(base_ts),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let make_delivery =
            |id: &str, member_id: &str, session_id: &str, status: DeliveryStatus| Delivery {
                id: id.into(),
                target_member_id: member_id.into(),
                target_session_id: session_id.into(),
                client_message_id: format!("cm-{id}"),
                status,
                updated_at: base_ts,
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
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            };

        let mut m1 = Message {
            id: "m1".into(),
            publication_id: Some("pub-1".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "Alice".into(),
            content: "Hello 100%_check ```rust\nfn main() {}\n```".into(),
            capabilities: vec![CapabilityReference::Skill {
                id: "sk1".into(),
                name: "Skill 1".into(),
            }],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: base_ts,
            deliveries: vec![make_delivery("d1", "a1", "s1", DeliveryStatus::Pending)],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut m1)
            .await
            .unwrap();

        let mut m2 = Message {
            id: "m2".into(),
            publication_id: Some("pub-2".into()),
            seq: 0,
            sender_id: "a1".into(),
            sender_name: "Bot1".into(),
            content: "Reply with ![img](https://example.com/a.png)".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![],
            mentioned_group_ids: vec!["g1".into()],
            group_mentions: vec![MessageGroupMention {
                group_id: "g1".into(),
                name: "Backend".into(),
            }],
            recipient_ids: vec!["a2".into()],
            reply_to_message_id: Some("m1".into()),
            created_at: base_ts + chrono::Duration::seconds(10),
            deliveries: vec![make_delivery("d2", "a2", "s2", DeliveryStatus::Queued)],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut m2)
            .await
            .unwrap();

        let mut m3 = Message {
            id: "m3".into(),
            publication_id: Some("pub-3".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "Alice".into(),
            content: "Plain note without code or image".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a2".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a2".into()],
            reply_to_message_id: None,
            created_at: base_ts + chrono::Duration::seconds(20),
            deliveries: vec![make_delivery("d3", "a2", "s2", DeliveryStatus::Received)],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut m3)
            .await
            .unwrap();

        // 1. Structured 17-field search: literal %/_ escaping in term, has_code, has_image, has_reply
        let term_page = storage
            .select_message_window_page(
                "r1",
                "c1",
                &MessageFilter {
                    search_filter: Some(MessageSearchFilter {
                        terms: vec!["100%_CHECK".into()],
                        has_code: Some(true),
                        has_image: Some(false),
                        has_reply: Some(false),
                        ..Default::default()
                    }),
                    limit: 20,
                    ..Default::default()
                },
                false,
            )
            .await
            .unwrap();
        assert_eq!(term_page.messages.len(), 1);
        assert_eq!(term_page.messages[0].id, "m1");

        // Positive targets OR rule: recipient_id=a1 OR group_name=backend -> matches m1 and m2
        let or_page = storage
            .select_message_window_page(
                "r1",
                "c1",
                &MessageFilter {
                    search_filter: Some(MessageSearchFilter {
                        recipient_ids: vec!["a1".into()],
                        group_names: vec!["backend".into()],
                        ..Default::default()
                    }),
                    limit: 20,
                    ..Default::default()
                },
                false,
            )
            .await
            .unwrap();
        assert_eq!(
            or_page
                .messages
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m1", "m2"]
        );

        // 2. list_message_updates respects retained_ids and seq ASC
        let updates = storage
            .list_message_updates(
                "r1",
                "c1",
                &["m3".into(), "m1".into(), "m2".into()],
                &["m3".into()],
                Some("a1"),
                Some("100%_"),
            )
            .await
            .unwrap();
        assert_eq!(
            updates.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["m1", "m3"]
        );

        // 3. select_active_queue_page counts only pending/submitting/queued (m1 & m2, not m3)
        let q1 = storage
            .select_active_queue_page("r1", "c1", None, None, 1)
            .await
            .unwrap();
        assert_eq!(q1.total_messages, 2);
        assert!(q1.has_more);
        assert_eq!(q1.messages.len(), 1);
        assert_eq!(q1.messages[0].id, "m2");
        assert_eq!(q1.next_before_seq, Some(2));

        let q2 = storage
            .select_active_queue_page("r1", "c1", None, q1.next_before_seq, 1)
            .await
            .unwrap();
        assert_eq!(q2.total_messages, 2);
        assert!(!q2.has_more);
        assert_eq!(q2.messages.len(), 1);
        assert_eq!(q2.messages[0].id, "m1");
        assert_eq!(q2.next_before_seq, None);

        // 4. Publication replay mismatch -> 409 publication_id_conflict
        let mut conflict = m1.clone();
        conflict.id = "m1-dup".into();
        conflict.content = "different content".into();
        let err = storage
            .publish_message_atomic("r1", "c1", &mut conflict)
            .await
            .unwrap_err();
        assert_eq!(err.code, "publication_id_conflict");

        // 5. delete_message_atomic soft-deletes message + deliveries + appends message_deleted event
        storage
            .delete_message_atomic("r1", "c1", "m1", Utc::now())
            .await
            .unwrap();
        assert!(storage
            .find_message("r1", "c1", "m1")
            .await
            .unwrap()
            .is_none());
        let events = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap();
        assert!(events
            .iter()
            .any(|e| e.kind == "message_deleted" && e.entity_id == "m1"));
        // Deleting again -> 404 message_not_found
        assert_eq!(
            storage
                .delete_message_atomic("r1", "c1", "m1", Utc::now())
                .await
                .unwrap_err()
                .code,
            "message_not_found"
        );
        // Re-publishing deleted publication_id -> 409 publication_cleared
        let mut replay_cleared = m1.clone();
        replay_cleared.id = "m1-cleared".into();
        assert_eq!(
            storage
                .publish_message_atomic("r1", "c1", &mut replay_cleared)
                .await
                .unwrap_err()
                .code,
            "publication_cleared"
        );
    }

    #[tokio::test]
    async fn defer_delivery_atomic_defers_submitting_with_next_attempt_at_gating() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("defer_delivery.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "s1".into(),
                    name: "s1".into(),
                    provider: "antigravity".into(),
                    runtime: "antigravity".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "User".into(),
                    initials: "U".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("s1".into()),
                    group_id: None,
                    name: "AgyBot".into(),
                    initials: "AB".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "antigravity".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let mut msg = Message {
            id: "m1".into(),
            publication_id: Some("pub-defer-1".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "User".into(),
            content: "hello".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![Delivery {
                id: "d1".into(),
                target_member_id: "a1".into(),
                target_session_id: "s1".into(),
                client_message_id: "cm-1".into(),
                status: DeliveryStatus::Pending,
                updated_at: now,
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
                submission_method: None,
                steered_turn_id: None,
                delivery_mode: conflua_domain::models::DeliveryMode::Push,
            }],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut msg)
            .await
            .unwrap();

        // Deferring while still `pending` (not `submitting`) must return false and emit no event.
        assert!(!storage
            .defer_delivery_atomic(
                "r1",
                "c1",
                "m1",
                "d1",
                "not submitting",
                now + chrono::Duration::seconds(30),
                now,
            )
            .await
            .unwrap());

        // Claim delivery -> transitions to `submitting`.
        let claimed = storage
            .claim_next_pending_delivery_in_channel("r1", "c1", &HashSet::new(), now)
            .await
            .unwrap()
            .expect("must claim pending delivery");
        assert_eq!(claimed.delivery.id, "d1");
        assert_eq!(claimed.delivery.status, DeliveryStatus::Submitting);

        let before_ev = storage.latest_event_id("r1", "c1").await.unwrap();
        let next_at = now + chrono::Duration::seconds(60);
        assert!(storage
            .defer_delivery_atomic(
                "r1",
                "c1",
                "m1",
                "d1",
                "等待当前会话轮次结束后投递",
                next_at,
                now,
            )
            .await
            .unwrap());

        // Delivery reverted to pending with retry note and delivery event recorded.
        let loaded = storage
            .find_message("r1", "c1", "m1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.deliveries[0].status, DeliveryStatus::Pending);
        assert_eq!(
            loaded.deliveries[0].note.as_deref(),
            Some("等待当前会话轮次结束后投递")
        );
        let events = storage
            .list_room_events_after("r1", "c1", before_ev, 10)
            .await
            .unwrap();
        assert!(events
            .iter()
            .any(|e| e.kind == "delivery" && e.entity_id == "d1"));

        // Before `next_attempt_at`: gated out of claim!
        assert!(storage
            .claim_next_pending_delivery_in_channel(
                "r1",
                "c1",
                &HashSet::new(),
                now + chrono::Duration::seconds(10),
            )
            .await
            .unwrap()
            .is_none());

        // At/after `next_attempt_at`: eligible to claim again!
        let reclaimed = storage
            .claim_next_pending_delivery_in_channel(
                "r1",
                "c1",
                &HashSet::new(),
                next_at + chrono::Duration::seconds(1),
            )
            .await
            .unwrap()
            .expect("must re-claim after next_attempt_at");
        assert_eq!(reclaimed.delivery.id, "d1");
        assert_eq!(reclaimed.delivery.status, DeliveryStatus::Submitting);
    }

    #[tokio::test]
    async fn codex_delivery_reconciliation_and_activation_lifecycle() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("codex_reconcile.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();

        for (sid, runtime) in [
            ("s-codex-1", "codex"),
            ("s-codex-busy", "codex"),
            ("s-claude", "claude"),
        ] {
            storage
                .upsert_session(
                    "r1",
                    &Session {
                        id: sid.into(),
                        name: sid.into(),
                        provider: runtime.into(),
                        runtime: runtime.into(),
                        model: None,
                        reasoning_effort: None,
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: runtime == "codex",
                    },
                )
                .await
                .unwrap();
        }
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "User".into(),
                    initials: "U".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        for (mid, sid) in [
            ("a1", "s-codex-1"),
            ("a2", "s-codex-busy"),
            ("a3", "s-claude"),
        ] {
            storage
                .insert_member(
                    "r1",
                    "c1",
                    &Member {
                        id: mid.into(),
                        kind: MemberKind::Agent,
                        session_id: Some(sid.into()),
                        group_id: None,
                        name: mid.into(),
                        initials: mid.into(),
                        presence: Presence::Available,
                        activity: "idle".into(),
                        activity_source: "runtime".into(),
                        observed_at: Some(now),
                        deleted_at: None,
                        hosting_mode: conflua_domain::models::HostingMode::Managed,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
        }

        let mut msg1 = Message {
            id: "m1".into(),
            publication_id: Some("pub-r1".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "User".into(),
            content: "msg 1".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into(), "a2".into(), "a3".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into(), "a2".into(), "a3".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![
                // Queued codex delivery eligible for activation
                Delivery {
                    id: "d-queued".into(),
                    target_member_id: "a1".into(),
                    target_session_id: "s-codex-1".into(),
                    client_message_id: "cm-queued".into(),
                    status: DeliveryStatus::Queued,
                    updated_at: now,
                    deleted_at: None,
                    queued_at: Some(now),
                    received_at: None,
                    received_item_id: None,
                    received_turn_id: None,
                    activation_attempted_at: None,
                    note: Some(QUEUED_NOTE.into()),
                    queued_submission_id: Some("qs-1".into()),
                    receipt: Some(serde_json::json!({})),
                    error: None,
                    submission_method: Some(SubmissionMethod::Queue),
                    steered_turn_id: None,
                    delivery_mode: conflua_domain::models::DeliveryMode::Push,
                },
                // Busy session: has a queued delivery AND another submitting delivery (in msg2)
                Delivery {
                    id: "d-busy-q".into(),
                    target_member_id: "a2".into(),
                    target_session_id: "s-codex-busy".into(),
                    client_message_id: "cm-busy-q".into(),
                    status: DeliveryStatus::Queued,
                    updated_at: now,
                    deleted_at: None,
                    queued_at: Some(now),
                    received_at: None,
                    received_item_id: None,
                    received_turn_id: None,
                    activation_attempted_at: None,
                    note: None,
                    queued_submission_id: Some("qs-busy".into()),
                    receipt: Some(serde_json::json!({})),
                    error: None,
                    submission_method: Some(SubmissionMethod::Queue),
                    steered_turn_id: None,
                    delivery_mode: conflua_domain::models::DeliveryMode::Push,
                },
                // Non-codex unknown delivery must be ignored by list_unconfirmed_codex_inputs
                Delivery {
                    id: "d-claude".into(),
                    target_member_id: "a3".into(),
                    target_session_id: "s-claude".into(),
                    client_message_id: "cm-claude".into(),
                    status: DeliveryStatus::Unknown,
                    updated_at: now,
                    deleted_at: None,
                    queued_at: None,
                    received_at: None,
                    received_item_id: None,
                    received_turn_id: None,
                    activation_attempted_at: None,
                    note: None,
                    queued_submission_id: None,
                    receipt: None,
                    error: Some("uncertain".into()),
                    submission_method: None,
                    steered_turn_id: None,
                    delivery_mode: conflua_domain::models::DeliveryMode::Push,
                },
            ],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut msg1)
            .await
            .unwrap();

        let mut msg2 = Message {
            id: "m2".into(),
            publication_id: Some("pub-r2".into()),
            seq: 0,
            sender_id: "u1".into(),
            sender_name: "User".into(),
            content: "msg 2".into(),
            capabilities: vec![],
            mentioned_member_ids: vec!["a1".into(), "a2".into()],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec!["a1".into(), "a2".into()],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![
                // Unknown codex delivery to be recovered via confirm_delivery_queued_atomic
                Delivery {
                    id: "d-unknown".into(),
                    target_member_id: "a1".into(),
                    target_session_id: "s-codex-1".into(),
                    client_message_id: "cm-unknown".into(),
                    status: DeliveryStatus::Unknown,
                    updated_at: now,
                    deleted_at: None,
                    queued_at: None,
                    received_at: None,
                    received_item_id: None,
                    received_turn_id: None,
                    activation_attempted_at: None,
                    note: None,
                    queued_submission_id: None,
                    receipt: None,
                    error: Some(INTERRUPTED_SUBMISSION_ERROR.into()),
                    submission_method: None,
                    steered_turn_id: None,
                    delivery_mode: conflua_domain::models::DeliveryMode::Push,
                },
                // Submitting delivery on s-codex-busy blocks activation candidates for s-codex-busy
                Delivery {
                    id: "d-busy-sub".into(),
                    target_member_id: "a2".into(),
                    target_session_id: "s-codex-busy".into(),
                    client_message_id: "cm-busy-sub".into(),
                    status: DeliveryStatus::Submitting,
                    updated_at: now,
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
                    submission_method: None,
                    steered_turn_id: None,
                    delivery_mode: conflua_domain::models::DeliveryMode::Push,
                },
            ],
        };
        storage
            .publish_message_atomic("r1", "c1", &mut msg2)
            .await
            .unwrap();

        // 1. list_unconfirmed_codex_inputs returns only codex queued/unknown inputs, not claude.
        let unconfirmed = storage.list_unconfirmed_codex_inputs().await.unwrap();
        assert!(!unconfirmed.contains_key("s-claude"));
        assert_eq!(
            unconfirmed.get("s-codex-1"),
            Some(&vec!["cm-queued".to_string(), "cm-unknown".to_string()])
        );
        assert_eq!(
            unconfirmed.get("s-codex-busy"),
            Some(&vec!["cm-busy-q".to_string()])
        );

        // 2. list_queued_activation_candidates excludes busy session and excluded_sessions.
        let cands = storage
            .list_queued_activation_candidates(&HashSet::new(), now)
            .await
            .unwrap();
        assert_eq!(
            cands,
            vec![QueuedActivationCandidate {
                room_id: "r1".into(),
                channel_id: "c1".into(),
                delivery_id: "d-queued".into(),
                target_session_id: "s-codex-1".into(),
                queued_submission_id: "qs-1".into(),
                client_message_id: "cm-queued".into(),
            }]
        );
        let excluded: HashSet<String> = ["s-codex-1".to_string()].into_iter().collect();
        assert!(storage
            .list_queued_activation_candidates(&excluded, now)
            .await
            .unwrap()
            .is_empty());

        // 3. claim_activation_atomic succeeds once, sets activation_attempted_at, emits event,
        // and prevents duplicate activation.
        let ev_before = storage.latest_event_id("r1", "c1").await.unwrap();
        assert!(storage
            .claim_activation_atomic("r1", "c1", "s-codex-1", "qs-1", Some("cm-queued"), now)
            .await
            .unwrap());
        assert!(!storage
            .claim_activation_atomic("r1", "c1", "s-codex-1", "qs-1", Some("cm-queued"), now)
            .await
            .unwrap());
        assert!(storage
            .list_queued_activation_candidates(&HashSet::new(), now)
            .await
            .unwrap()
            .is_empty());
        let events = storage
            .list_room_events_after("r1", "c1", ev_before, 20)
            .await
            .unwrap();
        assert!(events
            .iter()
            .any(|e| e.kind == "delivery" && e.entity_id == "d-queued"));

        // 4. set_delivery_note_atomic updates note & updated_at and appends delivery event.
        let ev_note = storage.latest_event_id("r1", "c1").await.unwrap();
        assert!(storage
            .set_delivery_note_atomic(
                "s-codex-1",
                "cm-queued",
                "已请求启动原队列首项，等待接收确认",
                now + chrono::Duration::seconds(1),
            )
            .await
            .unwrap());
        let loaded_m1 = storage
            .find_message("r1", "c1", "m1")
            .await
            .unwrap()
            .unwrap();
        let d_q = loaded_m1
            .deliveries
            .iter()
            .find(|d| d.id == "d-queued")
            .unwrap();
        assert_eq!(
            d_q.note.as_deref(),
            Some("已请求启动原队列首项，等待接收确认")
        );
        assert!(d_q.activation_attempted_at.is_some());
        assert!(!storage
            .list_room_events_after("r1", "c1", ev_note, 10)
            .await
            .unwrap()
            .is_empty());

        // 5. confirm_delivery_queued_atomic recovers unknown delivery to queued with stripped
        // receipt metadata and clears error.
        let receipt = serde_json::json!({
            "id": "qs-recovered",
            "clientUserMessageId": "cm-unknown",
            "extra": "meta",
            "input": [{"type": "text"}]
        });
        assert!(storage
            .confirm_delivery_queued_atomic(
                "s-codex-1",
                "cm-unknown",
                "qs-recovered",
                &receipt,
                now + chrono::Duration::seconds(2),
            )
            .await
            .unwrap());
        // Already queued -> second call returns false
        assert!(!storage
            .confirm_delivery_queued_atomic(
                "s-codex-1",
                "cm-unknown",
                "qs-recovered",
                &receipt,
                now + chrono::Duration::seconds(3),
            )
            .await
            .unwrap());
        let loaded_m2 = storage
            .find_message("r1", "c1", "m2")
            .await
            .unwrap()
            .unwrap();
        let d_u = loaded_m2
            .deliveries
            .iter()
            .find(|d| d.id == "d-unknown")
            .unwrap();
        assert_eq!(d_u.status, DeliveryStatus::Queued);
        assert_eq!(d_u.submission_method, Some(SubmissionMethod::Queue));
        assert_eq!(d_u.queued_submission_id.as_deref(), Some("qs-recovered"));
        assert_eq!(d_u.error, None);
        assert_eq!(d_u.note.as_deref(), Some(QUEUED_NOTE));
        assert_eq!(d_u.receipt, Some(serde_json::json!({ "extra": "meta" })));

        // Recovered queued delivery is now an activation candidate at/after now+2s!
        let cands_after = storage
            .list_queued_activation_candidates(&HashSet::new(), now + chrono::Duration::seconds(2))
            .await
            .unwrap();
        assert_eq!(cands_after.len(), 1);
        assert_eq!(cands_after[0].delivery_id, "d-unknown");

        // 6. confirm_delivery_received_atomic transitions queued delivery to received, clearing
        // error/note and writing a delivery room event.
        let ev_recv = storage.latest_event_id("r1", "c1").await.unwrap();
        assert!(storage
            .confirm_delivery_received_atomic(
                "s-codex-1",
                "cm-queued",
                "item-99",
                "turn-99",
                now + chrono::Duration::seconds(4),
            )
            .await
            .unwrap());
        // Already received -> idempotently returns false
        assert!(!storage
            .confirm_delivery_received_atomic(
                "s-codex-1",
                "cm-queued",
                "item-99",
                "turn-99",
                now + chrono::Duration::seconds(5),
            )
            .await
            .unwrap());
        let loaded_m1_after = storage
            .find_message("r1", "c1", "m1")
            .await
            .unwrap()
            .unwrap();
        let d_recv = loaded_m1_after
            .deliveries
            .iter()
            .find(|d| d.id == "d-queued")
            .unwrap();
        assert_eq!(d_recv.status, DeliveryStatus::Received);
        assert_eq!(d_recv.received_item_id.as_deref(), Some("item-99"));
        assert_eq!(d_recv.received_turn_id.as_deref(), Some("turn-99"));
        assert_eq!(d_recv.note, None);
        assert_eq!(d_recv.error, None);
        assert!(d_recv.received_at.is_some());
        assert!(storage
            .list_room_events_after("r1", "c1", ev_recv, 10)
            .await
            .unwrap()
            .iter()
            .any(|e| e.kind == "delivery" && e.entity_id == "d-queued"));

        // Confirmed delivery disappears from list_unconfirmed_codex_inputs.
        let unconfirmed_after = storage.list_unconfirmed_codex_inputs().await.unwrap();
        assert_eq!(
            unconfirmed_after.get("s-codex-1"),
            Some(&vec!["cm-unknown".to_string()])
        );
    }
}
