mod inbox_queue;
mod publish;
mod query;
#[cfg(test)]
mod tests;

use axum::http::HeaderMap;
use axum::routing::{delete, get, post};
use axum::Router;
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Channel, Member, MemberKind};
use conflua_domain::tsid::new_tsid;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

use crate::error::{
    normalize_source_channel_id, resolve_caller_room_session_member, validate_caller_room_session,
};
use crate::state::AppState;

use inbox_queue::{ack_member_inbox, get_member_inbox, queue_clear, queue_delete, queue_list};
use publish::{publish_as_human, publish_as_member};
use query::{
    delete_message, get_message, get_message_by_seq, get_publication_human, get_publication_member,
    list_messages, message_updates,
};

/// Resolve the publishing/querying sender across same-channel and same-room cross-channel calls.
/// Returns `(sender_channel_id, sender_channel_name, sender_member)`.
pub(super) async fn resolve_message_sender(
    state: &AppState,
    headers: &HeaderMap,
    ch: &Channel,
    target_members: &[Member],
    as_member_id: Option<&str>,
    source_channel_id: Option<&str>,
) -> Result<(String, String, Member), DomainError> {
    let explicit_source = normalize_source_channel_id(source_channel_id)?;
    match as_member_id {
        Some(mid) => {
            if let Some(resolved) = resolve_caller_room_session_member(
                state,
                headers,
                &ch.room_id,
                &ch.id,
                mid,
                explicit_source.as_deref(),
            )
            .await?
            {
                return Ok((resolved.channel_id, resolved.channel_name, resolved.member));
            }
            if explicit_source.as_deref().is_none_or(|src| src == ch.id) {
                if let Some(member) = target_members.iter().find(|m| m.id == mid) {
                    return Ok((ch.id.clone(), ch.name.clone(), member.clone()));
                }
            }
            let room_channels = state
                .storage
                .list_channels(&ch.room_id, Some("active"))
                .await?;
            for src_ch in room_channels {
                if src_ch.id == ch.id {
                    continue;
                }
                if explicit_source
                    .as_deref()
                    .is_some_and(|src| src != src_ch.id)
                {
                    continue;
                }
                if let Some(member) = state
                    .storage
                    .find_member(&ch.room_id, &src_ch.id, mid)
                    .await?
                {
                    return Ok((src_ch.id, src_ch.name, member));
                }
            }
            Err(DomainError::not_found(
                "member_not_found",
                "聊天室成员不存在",
            ))
        }
        None => {
            if let Some(resolved) = validate_caller_room_session(
                state,
                headers,
                &ch.room_id,
                &ch.id,
                explicit_source.as_deref(),
            )
            .await?
            {
                return Ok((resolved.channel_id, resolved.channel_name, resolved.member));
            }
            let human = target_members
                .iter()
                .find(|m| m.kind == MemberKind::Human)
                .cloned()
                .ok_or_else(|| DomainError::not_found("member_not_found", "聊天室成员不存在"))?;
            Ok((ch.id.clone(), ch.name.clone(), human))
        }
    }
}

pub(super) fn new_uuid_v4_string() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hasher = Sha256::new();
    hasher.update(new_tsid().as_bytes());
    hasher.update(new_tsid().as_bytes());
    hasher.update(seq.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes).to_string()
}

pub(super) const MAX_UPDATES_IDS: usize = 200;
pub(super) const MAX_KEYWORD_LENGTH: usize = 200;
pub(super) const MAX_PUBLICATION_ID_LENGTH: usize = 128;

pub(super) fn default_limit_50() -> i64 {
    50
}

pub(super) fn validation_error(message: impl Into<String>) -> DomainError {
    DomainError::invalid_input("validation_error", message)
}

pub(super) fn is_valid_publication_id(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_PUBLICATION_ID_LENGTH
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

pub(super) fn parse_pos_i64(raw: &str) -> Result<i64, DomainError> {
    let n = raw
        .trim()
        .parse::<i64>()
        .map_err(|_| validation_error("Validation error"))?;
    if n < 1 {
        return Err(validation_error("Validation error"));
    }
    Ok(n)
}

pub(super) fn parse_bool_query(raw: &str) -> Result<bool, DomainError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(validation_error("Validation error")),
    }
}

pub(super) fn parse_datetime_query(raw: &str) -> Result<DateTime<Utc>, DomainError> {
    let trimmed = raw.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(dt.with_timezone(&Utc));
    }
    for fmt in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Ok(naive.and_utc());
        }
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        if let Some(naive) = date.and_hms_opt(0, 0, 0) {
            return Ok(naive.and_utc());
        }
    }
    Err(validation_error("Validation error"))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/channel/{channel_id}/message",
            get(list_messages).post(publish_as_human),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/message",
            post(publish_as_member),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/inbox",
            get(get_member_inbox),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/inbox/ack",
            post(ack_member_inbox),
        )
        .route(
            "/channel/{channel_id}/message/updates",
            post(message_updates),
        )
        .route(
            "/channel/{channel_id}/message/by-seq/{seq}",
            get(get_message_by_seq),
        )
        .route(
            "/channel/{channel_id}/message/{message_id}",
            get(get_message).delete(delete_message),
        )
        .route(
            "/channel/{channel_id}/publication/{publication_id}",
            get(get_publication_human),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/publication/{publication_id}",
            get(get_publication_member),
        )
        .route(
            "/channel/{channel_id}/queue",
            get(queue_list).delete(queue_clear),
        )
        .route(
            "/channel/{channel_id}/queue/{message_id}",
            delete(queue_delete),
        )
}
