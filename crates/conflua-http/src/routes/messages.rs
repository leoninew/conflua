use axum::extract::{Extension, Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::markdown::inline_skills;
use conflua_domain::models::{
    dedup_preserve_order, expand_group_subtrees, validate_and_normalize_capabilities,
    validate_member_tree, CapabilityReference, Delivery, DeliveryMode, DeliveryStatus, HostingMode,
    MemberGroup, MemberKind, Message, MessageGroupMention,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::{
    validate_publication_replay, MessageFilter, MessageSearchFilter, PublicationRecord,
    PublishOutcome,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

fn new_uuid_v4_string() -> String {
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

use crate::error::{
    get_req_id, project_contents_images, project_message_images, project_messages_images,
    validate_caller_session, AppError, AppResult, ImagePathMode, JsonBody, RequestId,
};
use crate::state::AppState;

const MAX_UPDATES_IDS: usize = 200;
const MAX_KEYWORD_LENGTH: usize = 200;
const MAX_PUBLICATION_ID_LENGTH: usize = 128;

fn default_limit_50() -> i64 {
    50
}

fn validation_error(message: impl Into<String>) -> DomainError {
    DomainError::invalid_input("validation_error", message)
}

fn is_valid_publication_id(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_PUBLICATION_ID_LENGTH
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

fn parse_pos_i64(raw: &str) -> Result<i64, DomainError> {
    let n = raw
        .trim()
        .parse::<i64>()
        .map_err(|_| validation_error("Validation error"))?;
    if n < 1 {
        return Err(validation_error("Validation error"));
    }
    Ok(n)
}

fn parse_bool_query(raw: &str) -> Result<bool, DomainError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(validation_error("Validation error")),
    }
}

fn parse_datetime_query(raw: &str) -> Result<DateTime<Utc>, DomainError> {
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

struct ParsedMessageListQuery {
    member_id: Option<String>,
    keyword: Option<String>,
    search_filter: MessageSearchFilter,
    before_seq: Option<i64>,
    after_seq: Option<i64>,
    around_seq: Option<i64>,
    limit: i64,
}

fn parse_message_list_query(raw_qs: Option<&str>) -> Result<ParsedMessageListQuery, DomainError> {
    let mut member_id: Option<String> = None;
    let mut keyword: Option<String> = None;
    let mut before_seq: Option<i64> = None;
    let mut after_seq: Option<i64> = None;
    let mut around_seq: Option<i64> = None;
    let mut limit: i64 = default_limit_50();
    let mut sf = MessageSearchFilter::default();

    for (k, v) in url::form_urlencoded::parse(raw_qs.unwrap_or("").as_bytes()) {
        let key = k.as_ref();
        let val = v.into_owned();
        if val.contains('\0') {
            return Err(validation_error("Validation error"));
        }
        match key {
            "member_id" => {
                member_id = Some(val);
            }
            "keyword" => {
                if val.chars().count() > MAX_KEYWORD_LENGTH {
                    return Err(validation_error("Validation error"));
                }
                keyword = Some(val);
            }
            "sender_id" => sf.sender_ids.push(val),
            "exclude_sender_id" => sf.exclude_sender_ids.push(val),
            "recipient_id" => sf.recipient_ids.push(val),
            "exclude_recipient_id" => sf.exclude_recipient_ids.push(val),
            "group_id" => sf.group_ids.push(val),
            "exclude_group_id" => sf.exclude_group_ids.push(val),
            "group_name" => sf.group_names.push(val),
            "exclude_group_name" => sf.exclude_group_names.push(val),
            "term" => sf.terms.push(val),
            "exclude_term" => sf.exclude_terms.push(val),
            "after" | "since" => {
                sf.created_after = Some(parse_datetime_query(&val)?);
            }
            "before" | "until" => {
                sf.created_before = Some(parse_datetime_query(&val)?);
            }
            "seq_min" => {
                sf.seq_min = Some(parse_pos_i64(&val)?);
            }
            "seq_max" => {
                sf.seq_max = Some(parse_pos_i64(&val)?);
            }
            "has_reply" => {
                sf.has_reply = Some(parse_bool_query(&val)?);
            }
            "has_code" => {
                sf.has_code = Some(parse_bool_query(&val)?);
            }
            "has_image" => {
                sf.has_image = Some(parse_bool_query(&val)?);
            }
            "before_seq" => {
                before_seq = Some(parse_pos_i64(&val)?);
            }
            "after_seq" => {
                after_seq = Some(parse_pos_i64(&val)?);
            }
            "around_seq" => {
                around_seq = Some(parse_pos_i64(&val)?);
            }
            "limit" => {
                let n = val
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| validation_error("Validation error"))?;
                if !(1..=200).contains(&n) {
                    return Err(validation_error("Validation error"));
                }
                limit = n;
            }
            _ => {}
        }
    }

    let cursor_count = usize::from(before_seq.is_some())
        + usize::from(after_seq.is_some())
        + usize::from(around_seq.is_some());
    if cursor_count > 1 {
        return Err(validation_error(
            "before_seq、after_seq、around_seq 只能指定一个",
        ));
    }

    let search_filter = sf.validate_and_normalize()?;
    Ok(ParsedMessageListQuery {
        member_id,
        keyword,
        search_filter,
        before_seq,
        after_seq,
        around_seq,
        limit,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PublishMessageBody {
    #[serde(alias = "publication_id")]
    publication_id: String,
    content: String,
    #[serde(default, alias = "mentioned_member_ids")]
    mentioned_member_ids: Vec<String>,
    #[serde(default, alias = "mentioned_group_ids")]
    mentioned_group_ids: Vec<String>,
    #[serde(default, alias = "reply_to_message_id")]
    reply_to_message_id: Option<String>,
    #[serde(default, alias = "reply_to_message_seq")]
    reply_to_message_seq: Option<i64>,
    #[serde(default)]
    capabilities: Vec<CapabilityReference>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MessageUpdatesBody {
    #[serde(alias = "message_ids")]
    message_ids: Vec<String>,
    #[serde(default, alias = "retained_ids")]
    retained_ids: Vec<String>,
    #[serde(default, alias = "member_id")]
    member_id: Option<String>,
    #[serde(default)]
    keyword: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AckInboxBody {
    #[serde(default, alias = "delivery_ids")]
    delivery_ids: Vec<String>,
    #[serde(default, alias = "up_to_seq")]
    up_to_seq: Option<i64>,
}

struct ParsedInboxListQuery {
    limit: i64,
    include_acked: bool,
}

fn parse_inbox_list_query(raw_qs: Option<&str>) -> Result<ParsedInboxListQuery, DomainError> {
    let mut limit: i64 = default_limit_50();
    let mut include_acked = false;
    for (k, v) in url::form_urlencoded::parse(raw_qs.unwrap_or("").as_bytes()) {
        let key = k.as_ref();
        let val = v.into_owned();
        if val.contains('\0') {
            return Err(validation_error("Validation error"));
        }
        match key {
            "limit" => {
                let n = val
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| validation_error("Validation error"))?;
                if !(1..=200).contains(&n) {
                    return Err(validation_error("Validation error"));
                }
                limit = n;
            }
            "include_acked" | "includeAcked" => {
                include_acked = parse_bool_query(&val)?;
            }
            _ => {}
        }
    }
    Ok(ParsedInboxListQuery {
        limit,
        include_acked,
    })
}

struct ParsedQueueListQuery {
    member_id: Option<String>,
    before_seq: Option<i64>,
    limit: i64,
}

fn parse_queue_list_query(raw_qs: Option<&str>) -> Result<ParsedQueueListQuery, DomainError> {
    let mut member_id: Option<String> = None;
    let mut before_seq: Option<i64> = None;
    let mut limit: i64 = default_limit_50();
    for (k, v) in url::form_urlencoded::parse(raw_qs.unwrap_or("").as_bytes()) {
        let key = k.as_ref();
        let val = v.into_owned();
        if val.contains('\0') {
            return Err(validation_error("Validation error"));
        }
        match key {
            "member_id" => {
                member_id = Some(val);
            }
            "before_seq" => {
                before_seq = Some(parse_pos_i64(&val)?);
            }
            "limit" => {
                let n = val
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| validation_error("Validation error"))?;
                if !(1..=200).contains(&n) {
                    return Err(validation_error("Validation error"));
                }
                limit = n;
            }
            _ => {}
        }
    }
    Ok(ParsedQueueListQuery {
        member_id,
        before_seq,
        limit,
    })
}

struct ParsedQueueClearQuery {
    member_id: Option<String>,
    clear_codex: bool,
}

fn parse_queue_clear_query(raw_qs: Option<&str>) -> Result<ParsedQueueClearQuery, DomainError> {
    let mut member_id: Option<String> = None;
    let mut clear_codex = false;
    for (k, v) in url::form_urlencoded::parse(raw_qs.unwrap_or("").as_bytes()) {
        let key = k.as_ref();
        let val = v.into_owned();
        if val.contains('\0') {
            return Err(validation_error("Validation error"));
        }
        match key {
            "member_id" | "memberId" => {
                member_id = Some(val);
            }
            "clear_codex" | "clearCodex" => {
                clear_codex = parse_bool_query(&val)?;
            }
            _ => {
                return Err(validation_error("Validation error"));
            }
        }
    }
    Ok(ParsedQueueClearQuery {
        member_id,
        clear_codex,
    })
}

async fn list_messages(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    RawQuery(raw_qs): RawQuery,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let query =
        parse_message_list_query(raw_qs.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(ref mid) = query.member_id {
        let found = state
            .storage
            .find_member(&ch.room_id, &ch.id, mid)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        if found.is_none() {
            return Err(AppError::new(
                DomainError::not_found("member_not_found", "聊天室成员不存在"),
                rid,
            ));
        }
    }

    let filter = MessageFilter {
        member_id: query.member_id,
        keyword: query.keyword,
        search_filter: (!query.search_filter.is_empty()).then_some(query.search_filter),
        before_seq: query.before_seq,
        after_seq: query.after_seq,
        since: None,
        until: None,
        limit: query.limit,
    };

    let mut page = if let Some(around) = query.around_seq {
        state
            .storage
            .select_around_message_window(&ch.room_id, &ch.id, around, &filter)
            .await
            .map_err(|e| AppError::new(e, rid))?
    } else if query.after_seq.is_some() {
        state
            .storage
            .select_message_window_page(&ch.room_id, &ch.id, &filter, true)
            .await
            .map_err(|e| AppError::new(e, rid))?
    } else {
        state
            .storage
            .select_message_window_page(&ch.room_id, &ch.id, &filter, false)
            .await
            .map_err(|e| AppError::new(e, rid))?
    };

    project_messages_images(&state, &ch.room_id, &ch.id, &mut page.messages, image_mode).await;

    let next_before_seq = if page.has_more {
        page.messages.first().map(|m| m.seq)
    } else {
        None
    };
    let next_after_seq = if page.has_newer {
        page.messages.last().map(|m| m.seq)
    } else {
        None
    };

    Ok(Json(json!({
        "messages": page.messages,
        "hasMore": page.has_more,
        "nextBeforeSeq": next_before_seq,
        "hasNewer": page.has_newer,
        "nextAfterSeq": next_after_seq,
    }))
    .into_response())
}

/// Trim an ascending message window fetched with `limit + 1` while preserving chronological order.
#[cfg(test)]
fn paginate_ascending_window(rows: &mut Vec<Message>, limit: usize) -> (bool, Option<i64>) {
    let has_more = rows.len() > limit;
    if has_more {
        let excess = rows.len() - limit;
        rows.drain(..excess);
    }
    let next_before_seq = rows.first().map(|m| m.seq);
    (has_more, next_before_seq)
}

async fn publish_internal(
    state: AppState,
    channel_id: String,
    as_member_id: Option<String>,
    body: PublishMessageBody,
    headers: HeaderMap,
    rid: String,
) -> AppResult {
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;

    // DTO-level validation aligned with Python CreateMessage (all -> 422 validation_error)
    if !is_valid_publication_id(&body.publication_id) {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    if body.content.contains('\0')
        || body.mentioned_member_ids.iter().any(|s| s.contains('\0'))
        || body.mentioned_group_ids.iter().any(|s| s.contains('\0'))
        || body
            .reply_to_message_id
            .as_ref()
            .is_some_and(|s| s.contains('\0'))
    {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    let content = body.content.trim().to_string();
    if content.is_empty() {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    if body.reply_to_message_id.is_some() && body.reply_to_message_seq.is_some() {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    if body.reply_to_message_seq.is_some_and(|s| s < 1) {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    let capabilities = validate_and_normalize_capabilities(body.capabilities)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let skill_ids: HashSet<&str> = capabilities
        .iter()
        .filter(|c| c.kind() == "skill")
        .map(CapabilityReference::id)
        .collect();
    if inline_skills(&content)
        .iter()
        .any(|r| !skill_ids.contains(r.id.as_str()))
    {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    let mentioned_member_ids = dedup_preserve_order(body.mentioned_member_ids);
    let mentioned_group_ids = dedup_preserve_order(body.mentioned_group_ids);
    if mentioned_member_ids.is_empty() && mentioned_group_ids.is_empty() {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    if content.chars().count() > state.config.message_max_length {
        return Err(AppError::new(
            DomainError::invalid_input(
                "message_too_long",
                format!(
                    "消息内容不能超过 {} 个字符",
                    state.config.message_max_length
                ),
            ),
            rid,
        ));
    }
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let sender = match &as_member_id {
        Some(mid) => members
            .iter()
            .find(|m| m.id == *mid)
            .cloned()
            .ok_or_else(|| {
                AppError::new(
                    DomainError::not_found("member_not_found", "聊天室成员不存在"),
                    rid.clone(),
                )
            })?,
        None => members
            .iter()
            .find(|m| m.kind == MemberKind::Human)
            .cloned()
            .ok_or_else(|| {
                AppError::new(
                    DomainError::not_found("member_not_found", "聊天室成员不存在"),
                    rid.clone(),
                )
            })?,
    };

    if sender.kind == MemberKind::Human && mentioned_member_ids.iter().any(|id| id == &sender.id) {
        return Err(AppError::new(
            DomainError::invalid_input("self_recipient_forbidden", "不能将消息发送给自己"),
            rid,
        ));
    }

    let reply_to_message_id = if let Some(seq) = body.reply_to_message_seq {
        let target = state
            .storage
            .find_message_by_seq(&ch.room_id, &ch.id, seq)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
            .ok_or_else(|| {
                AppError::new(
                    DomainError::invalid_input("reply_message_not_found", "引用的消息不存在"),
                    rid.clone(),
                )
            })?;
        Some(target.id)
    } else {
        body.reply_to_message_id
    };

    // Idempotent publication lookup (including cleared/deleted guard & payload conflict check)
    if let Some(record) = state
        .storage
        .find_publication_state(&ch.room_id, &ch.id, &sender.id, &body.publication_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
    {
        match record {
            PublicationRecord::Cleared => {
                return Err(AppError::new(
                    DomainError::conflict(
                        "publication_cleared",
                        "该发布记录已清空，请使用新的发布标识",
                    ),
                    rid,
                ));
            }
            PublicationRecord::Active(mut existing) => {
                validate_publication_replay(
                    &existing,
                    &content,
                    &mentioned_member_ids,
                    &mentioned_group_ids,
                    reply_to_message_id.as_deref(),
                    &capabilities,
                )
                .map_err(|e| AppError::new(e, rid))?;
                project_message_images(&state, &ch.room_id, &ch.id, &mut existing, image_mode)
                    .await;
                return Ok((StatusCode::OK, Json(*existing)).into_response());
            }
        }
    }

    if body.reply_to_message_seq.is_none() {
        if let Some(ref reply_id) = reply_to_message_id {
            let exists = state
                .storage
                .message_exists_in_channel(&ch.room_id, &ch.id, reply_id)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            if !exists {
                return Err(AppError::new(
                    DomainError::invalid_input("reply_message_not_found", "引用的消息不存在"),
                    rid,
                ));
            }
        }
    }

    // Validate mentioned groups & expand subtrees
    let mut group_mentions = Vec::new();
    let mut expanded_groups = HashSet::new();
    if !mentioned_group_ids.is_empty() {
        let groups = state
            .storage
            .list_member_groups(&ch.room_id, &ch.id)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        let groups_by_id: HashMap<String, MemberGroup> =
            groups.iter().map(|g| (g.id.clone(), g.clone())).collect();
        for gid in &mentioned_group_ids {
            let Some(g) = groups_by_id.get(gid) else {
                return Err(AppError::new(
                    DomainError::not_found("member_group_not_found", "成员分组不存在"),
                    rid,
                ));
            };
            group_mentions.push(MessageGroupMention {
                group_id: g.id.clone(),
                name: g.name.clone(),
            });
        }
        validate_member_tree(&groups, &members).map_err(|e| AppError::new(e, rid.clone()))?;
        expanded_groups = expand_group_subtrees(&groups_by_id, &mentioned_group_ids);
    }

    // Validate all mentioned member IDs exist in active channel members
    let active_member_ids: HashSet<&str> = members.iter().map(|m| m.id.as_str()).collect();
    if mentioned_member_ids
        .iter()
        .any(|mid| !active_member_ids.contains(mid.as_str()))
    {
        return Err(AppError::new(
            DomainError::invalid_input("message_member_not_found", "@ 成员不存在"),
            rid,
        ));
    }

    let mention_set: HashSet<&str> = mentioned_member_ids.iter().map(String::as_str).collect();
    let recipient_ids: Vec<String> = members
        .iter()
        .filter(|m| {
            m.id != sender.id
                && (mention_set.contains(m.id.as_str())
                    || m.group_id
                        .as_deref()
                        .is_some_and(|gid| expanded_groups.contains(gid)))
                && (m.kind == MemberKind::Human || m.session_id.is_some())
        })
        .map(|m| m.id.clone())
        .collect();
    if recipient_ids.is_empty() {
        if sender.kind != MemberKind::Human {
            return Err(AppError::new(
                DomainError::invalid_input(
                    "no_other_recipients",
                    "排除发布成员后没有实际接收人，请 @ 其他成员",
                ),
                rid,
            ));
        }
        return Err(AppError::new(
            DomainError::invalid_input("no_recipients", "没有可用的接收成员"),
            rid,
        ));
    }

    let now = Utc::now();
    let msg_id = new_tsid();
    let recipient_set: HashSet<&str> = recipient_ids.iter().map(String::as_str).collect();
    let mut deliveries = Vec::new();
    for target in &members {
        if recipient_set.contains(target.id.as_str()) && target.kind == MemberKind::Agent {
            if let Some(sess_id) = &target.session_id {
                let is_external = target.hosting_mode == HostingMode::External;
                deliveries.push(Delivery {
                    id: new_tsid(),
                    target_member_id: target.id.clone(),
                    target_session_id: sess_id.clone(),
                    client_message_id: new_uuid_v4_string(),
                    status: if is_external {
                        DeliveryStatus::Queued
                    } else {
                        DeliveryStatus::Pending
                    },
                    updated_at: now,
                    deleted_at: None,
                    queued_at: is_external.then_some(now),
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
                    delivery_mode: if is_external {
                        DeliveryMode::Pull
                    } else {
                        DeliveryMode::Push
                    },
                });
            }
        }
    }

    let mut message = Message {
        id: msg_id,
        publication_id: Some(body.publication_id),
        seq: 0,
        sender_id: sender.id,
        sender_name: sender.name,
        content,
        capabilities,
        mentioned_member_ids,
        mentioned_group_ids,
        group_mentions,
        recipient_ids,
        reply_to_message_id,
        created_at: now,
        deliveries,
    };

    match state
        .storage
        .publish_message_active_atomic(&ch.room_id, &ch.id, &mut message)
        .await
        .map_err(|e| AppError::new(e, rid))?
    {
        PublishOutcome::Existing(mut existing) => {
            project_message_images(&state, &ch.room_id, &ch.id, &mut existing, image_mode).await;
            Ok((StatusCode::OK, Json(existing)).into_response())
        }
        PublishOutcome::Created(mut created) => {
            if created
                .deliveries
                .iter()
                .any(|d| d.delivery_mode == DeliveryMode::Push)
            {
                state.runtime_adapter.wake_dispatcher();
            }
            project_message_images(&state, &ch.room_id, &ch.id, &mut created, image_mode).await;
            Ok((StatusCode::CREATED, Json(created)).into_response())
        }
    }
}

async fn publish_as_human(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<PublishMessageBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    publish_internal(state, channel_id, None, body, headers, rid).await
}

async fn publish_as_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<PublishMessageBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    publish_internal(state, channel_id, Some(member_id), body, headers, rid).await
}

async fn get_message(
    State(state): State<AppState>,
    Path((channel_id, message_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut msg = state
        .storage
        .find_message(&ch.room_id, &ch.id, &message_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("message_not_found", "消息不存在"),
                rid,
            )
        })?;
    project_message_images(&state, &ch.room_id, &ch.id, &mut msg, image_mode).await;
    Ok(Json(msg).into_response())
}

async fn get_message_by_seq(
    State(state): State<AppState>,
    Path((channel_id, raw_seq)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let seq = parse_pos_i64(&raw_seq).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut msg = state
        .storage
        .find_message_by_seq(&ch.room_id, &ch.id, seq)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("message_not_found", "消息不存在"),
                rid,
            )
        })?;
    project_message_images(&state, &ch.room_id, &ch.id, &mut msg, image_mode).await;
    Ok(Json(msg).into_response())
}

async fn delete_message(
    State(state): State<AppState>,
    Path((channel_id, message_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    state
        .storage
        .delete_message_atomic(&ch.room_id, &ch.id, &message_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn message_updates(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<MessageUpdatesBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    if body.message_ids.len() > MAX_UPDATES_IDS
        || body.retained_ids.len() > MAX_UPDATES_IDS
        || body.message_ids.iter().any(|s| s.contains('\0'))
        || body.retained_ids.iter().any(|s| s.contains('\0'))
        || body.member_id.as_ref().is_some_and(|s| s.contains('\0'))
        || body
            .keyword
            .as_ref()
            .is_some_and(|s| s.contains('\0') || s.chars().count() > MAX_KEYWORD_LENGTH)
    {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(ref mid) = body.member_id {
        let found = state
            .storage
            .find_member(&ch.room_id, &ch.id, mid)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        if found.is_none() {
            return Err(AppError::new(
                DomainError::not_found("member_not_found", "聊天室成员不存在"),
                rid,
            ));
        }
    }

    let mut messages = state
        .storage
        .list_message_updates(
            &ch.room_id,
            &ch.id,
            &body.message_ids,
            &body.retained_ids,
            body.member_id.as_deref(),
            body.keyword.as_deref(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    project_messages_images(&state, &ch.room_id, &ch.id, &mut messages, image_mode).await;
    Ok(Json(messages).into_response())
}

async fn get_publication_internal(
    state: AppState,
    channel_id: String,
    member_id: Option<String>,
    publication_id: String,
    headers: HeaderMap,
    rid: String,
) -> AppResult {
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let publisher_id = match member_id {
        Some(mid) => members
            .into_iter()
            .find(|m| m.id == mid)
            .map(|m| m.id)
            .ok_or_else(|| {
                AppError::new(
                    DomainError::not_found("member_not_found", "聊天室成员不存在"),
                    rid.clone(),
                )
            })?,
        None => members
            .into_iter()
            .find(|m| m.kind == MemberKind::Human)
            .map(|m| m.id)
            .ok_or_else(|| {
                AppError::new(
                    DomainError::not_found("member_not_found", "聊天室成员不存在"),
                    rid.clone(),
                )
            })?,
    };
    let mut msg = state
        .storage
        .find_publication(&ch.room_id, &ch.id, &publisher_id, &publication_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("publication_not_found", "发布记录不存在"),
                rid,
            )
        })?;
    project_message_images(&state, &ch.room_id, &ch.id, &mut msg, image_mode).await;
    Ok(Json(msg).into_response())
}

async fn get_publication_human(
    State(state): State<AppState>,
    Path((channel_id, publication_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    get_publication_internal(state, channel_id, None, publication_id, headers, rid).await
}

async fn get_publication_member(
    State(state): State<AppState>,
    Path((channel_id, member_id, publication_id)): Path<(String, String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    get_publication_internal(
        state,
        channel_id,
        Some(member_id),
        publication_id,
        headers,
        rid,
    )
    .await
}

async fn queue_list(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    RawQuery(raw_qs): RawQuery,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let query =
        parse_queue_list_query(raw_qs.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(ref mid) = query.member_id {
        let found = state
            .storage
            .find_member(&ch.room_id, &ch.id, mid)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        if found.is_none() {
            return Err(AppError::new(
                DomainError::not_found("member_not_found", "聊天室成员不存在"),
                rid,
            ));
        }
    }
    let mut page = state
        .storage
        .select_active_queue_page(
            &ch.room_id,
            &ch.id,
            query.member_id.as_deref(),
            query.before_seq,
            query.limit,
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    project_messages_images(&state, &ch.room_id, &ch.id, &mut page.messages, image_mode).await;
    Ok(Json(json!({
        "messages": page.messages,
        "totalMessages": page.total_messages,
        "hasMore": page.has_more,
        "nextBeforeSeq": page.next_before_seq,
    }))
    .into_response())
}

async fn clear_codex_queue_targets(
    state: &AppState,
    targets: &[(String, Option<String>)],
) -> Value {
    let mut deleted = 0u64;
    let mut not_found = 0u64;
    let mut rejected = 0u64;
    let mut unknown = 0u64;
    let mut without_receipt = 0u64;

    for (session_id, submission_id) in targets {
        let Some(sub_id) = submission_id.as_deref().filter(|s| !s.is_empty()) else {
            without_receipt += 1;
            continue;
        };
        match state
            .runtime_adapter
            .delete_codex_queued_submission(session_id, sub_id)
            .await
        {
            Ok(res) => match res
                .get("deleted")
                .and_then(Value::as_bool)
                .or_else(|| res.as_bool())
            {
                Some(true) => deleted += 1,
                Some(false) => not_found += 1,
                None => unknown += 1,
            },
            Err(err)
                if matches!(
                    err.kind,
                    DomainErrorKind::Conflict | DomainErrorKind::InvalidInput
                ) || err.code == "queue_rejected" =>
            {
                tracing::warn!(
                    session_id = %session_id,
                    code = %err.code,
                    "Codex rejected queue deletion"
                );
                rejected += 1;
            }
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    code = %err.code,
                    "Codex queue deletion outcome unknown"
                );
                unknown += 1;
            }
        }
    }

    json!({
        "deleted": deleted,
        "notFound": not_found,
        "rejected": rejected,
        "unknown": unknown,
        "withoutReceipt": without_receipt,
    })
}

async fn queue_clear(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    RawQuery(raw_qs): RawQuery,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let query =
        parse_queue_clear_query(raw_qs.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(mid) = query.member_id.as_deref() {
        let found = state
            .storage
            .find_member(&ch.room_id, &ch.id, mid)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        if found.is_none() {
            return Err(AppError::new(
                DomainError::not_found("member_not_found", "聊天室成员不存在"),
                rid,
            ));
        }
    }
    let outcome = state
        .storage
        .cancel_unfinished_deliveries_for_channel_scoped(
            &ch.room_id,
            &ch.id,
            query.member_id.as_deref(),
            query.clear_codex,
            Utc::now(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    if query.clear_codex {
        let codex_queue = clear_codex_queue_targets(&state, &outcome.codex_targets).await;
        Ok(Json(json!({
            "removedMessages": outcome.removed_messages,
            "codexQueue": codex_queue,
        }))
        .into_response())
    } else {
        Ok(Json(json!({
            "removedMessages": outcome.removed_messages,
        }))
        .into_response())
    }
}

async fn queue_delete(
    State(state): State<AppState>,
    Path((channel_id, message_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let cleared = state
        .storage
        .cancel_unfinished_deliveries_for_message(&ch.room_id, &ch.id, &message_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "removedMessages": u64::from(cleared > 0),
    }))
    .into_response())
}

async fn get_member_inbox(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    RawQuery(raw_qs): RawQuery,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let query =
        parse_inbox_list_query(raw_qs.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(caller_member_id) = validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
    {
        if caller_member_id != member_id {
            return Err(AppError::new(
                DomainError::forbidden("inbox_member_mismatch", "无权读取其他成员的收件箱"),
                rid,
            ));
        }
    }
    let found = state
        .storage
        .find_member(&ch.room_id, &ch.id, &member_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if found.is_none() {
        return Err(AppError::new(
            DomainError::not_found("member_not_found", "聊天室成员不存在"),
            rid,
        ));
    }

    let mut page = state
        .storage
        .list_member_inbox(
            &ch.room_id,
            &ch.id,
            &member_id,
            query.limit,
            query.include_acked,
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;

    if image_mode == ImagePathMode::Local && !page.items.is_empty() {
        let mut refs: Vec<&mut String> = page
            .items
            .iter_mut()
            .map(|item| &mut item.message.content)
            .collect();
        project_contents_images(&state, &ch.room_id, &ch.id, &mut refs, image_mode).await;
    }

    let items: Vec<Value> = page
        .items
        .into_iter()
        .map(|item| {
            json!({
                "deliveryId": item.delivery_id,
                "status": item.status,
                "deliveryMode": item.delivery_mode,
                "createdAt": item.created_at,
                "receivedAt": item.received_at,
                "message": item.message,
            })
        })
        .collect();

    Ok(Json(json!({
        "channelId": ch.id,
        "memberId": member_id,
        "eventId": page.event_id,
        "items": items,
        "hasMore": page.has_more,
    }))
    .into_response())
}

async fn ack_member_inbox(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<AckInboxBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if body.delivery_ids.iter().any(|id| id.contains('\0')) {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    if body.up_to_seq.is_some_and(|seq| seq < 1) {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    let has_ids = body.delivery_ids.iter().any(|id| !id.trim().is_empty());
    if !has_ids && body.up_to_seq.is_none() {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(caller_member_id) = validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
    {
        if caller_member_id != member_id {
            return Err(AppError::new(
                DomainError::forbidden("inbox_member_mismatch", "无权确认其他成员的收件箱"),
                rid,
            ));
        }
    }
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let found = state
        .storage
        .find_member(&ch.room_id, &ch.id, &member_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if found.is_none() {
        return Err(AppError::new(
            DomainError::not_found("member_not_found", "聊天室成员不存在"),
            rid,
        ));
    }

    let res = state
        .storage
        .ack_member_inbox_atomic(
            &ch.room_id,
            &ch.id,
            &member_id,
            &body.delivery_ids,
            body.up_to_seq,
            Utc::now(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;

    Ok(Json(json!({
        "ackedCount": res.acked_count,
        "deliveryIds": res.delivery_ids,
        "eventId": res.event_id,
    }))
    .into_response())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn stub_message(seq: i64) -> Message {
        Message {
            id: format!("msg-{seq}"),
            publication_id: None,
            seq,
            sender_id: "sender".to_string(),
            sender_name: "sender".to_string(),
            content: format!("body-{seq}"),
            capabilities: Vec::new(),
            mentioned_member_ids: Vec::new(),
            mentioned_group_ids: Vec::new(),
            group_mentions: Vec::new(),
            recipient_ids: Vec::new(),
            reply_to_message_id: None,
            created_at: Utc::now(),
            deliveries: Vec::new(),
        }
    }

    #[test]
    fn paginate_ascending_window_keeps_chronological_order_and_cursor() {
        let mut rows = vec![stub_message(1), stub_message(2), stub_message(3)];
        let (has_more, next_before_seq) = paginate_ascending_window(&mut rows, 2);
        assert!(has_more);
        assert_eq!(next_before_seq, Some(2));
        let seqs: Vec<i64> = rows.iter().map(|m| m.seq).collect();
        assert_eq!(seqs, vec![2, 3]);

        let mut exact = vec![stub_message(1), stub_message(2)];
        let (has_more_exact, next_exact) = paginate_ascending_window(&mut exact, 2);
        assert!(!has_more_exact);
        assert_eq!(next_exact, Some(1));
        assert_eq!(exact.iter().map(|m| m.seq).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[tokio::test]
    async fn concurrent_publish_assigns_unique_contiguous_seqs() {
        use conflua_domain::models::{
            Channel, ChannelStatus, Member, Presence, Room, WorkspaceKind,
        };
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("concurrent.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 8).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        let room = Room {
            id: "r1".into(),
            name: "room".into(),
            workspace_path: dir.path().to_string_lossy().to_string(),
            raw_workspace_path: dir.path().to_string_lossy().to_string(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
        };
        storage.insert_room(&room).await.unwrap();
        let ch = Channel {
            id: "c1".into(),
            room_id: "r1".into(),
            name: "general".into(),
            description: String::new(),
            working_path: room.workspace_path.clone(),
            is_default: true,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(now),
            archived_at: None,
        };
        storage.insert_channel(&ch).await.unwrap();
        let human = Member {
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
        };
        let session = conflua_domain::models::Session {
            id: "sess-a1".into(),
            name: "bot session".into(),
            provider: "codex".into(),
            runtime: "codex".into(),
            presence: Presence::Available,
            model: None,
            reasoning_effort: None,
            observed_at: Some(now),
            can_rename: false,
        };
        storage.upsert_session("r1", &session).await.unwrap();
        let unbound_agent = Member {
            id: "a_unbound".into(),
            kind: MemberKind::Agent,
            session_id: None,
            group_id: None,
            name: "unbound".into(),
            initials: "u".into(),
            presence: Presence::Available,
            activity: "idle".into(),
            activity_source: "member".into(),
            observed_at: Some(now),
            deleted_at: None,
            hosting_mode: conflua_domain::models::HostingMode::Managed,
            last_external_seen_at: None,
        };
        let agent = Member {
            id: "a1".into(),
            kind: MemberKind::Agent,
            session_id: Some("sess-a1".into()),
            group_id: None,
            name: "bot".into(),
            initials: "b".into(),
            presence: Presence::Available,
            activity: "idle".into(),
            activity_source: "member".into(),
            observed_at: Some(now),
            deleted_at: None,
            hosting_mode: conflua_domain::models::HostingMode::Managed,
            last_external_seen_at: None,
        };
        storage.insert_member("r1", "c1", &human).await.unwrap();
        storage
            .insert_member("r1", "c1", &unbound_agent)
            .await
            .unwrap();
        storage.insert_member("r1", "c1", &agent).await.unwrap();

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();

        // Mentioning only an unbound agent must return 422 no_recipients.
        let err = publish_internal(
            state.clone(),
            "c1".into(),
            None,
            PublishMessageBody {
                publication_id: "pub-unbound".into(),
                content: "should fail".into(),
                mentioned_member_ids: vec!["a_unbound".into()],
                mentioned_group_ids: Vec::new(),
                reply_to_message_id: None,
                reply_to_message_seq: None,
                capabilities: Vec::new(),
            },
            HeaderMap::new(),
            "req-unbound".into(),
        )
        .await
        .expect_err("unbound agent must fail with no_recipients");
        assert_eq!(err.domain.code, "no_recipients");
        assert_eq!(
            err.into_response().status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );

        let mut handles = Vec::new();
        for i in 0..16 {
            let st = state.clone();
            handles.push(tokio::spawn(async move {
                let body = PublishMessageBody {
                    publication_id: format!("pub-{i}"),
                    content: format!("msg-{i}"),
                    mentioned_member_ids: vec!["a1".into()],
                    mentioned_group_ids: Vec::new(),
                    reply_to_message_id: None,
                    reply_to_message_seq: None,
                    capabilities: Vec::new(),
                };
                publish_internal(
                    st,
                    "c1".into(),
                    None,
                    body,
                    HeaderMap::new(),
                    format!("req-{i}"),
                )
                .await
            }));
        }
        for h in handles {
            let resp = h.await.unwrap().expect("publish must succeed");
            assert_eq!(resp.status(), StatusCode::CREATED);
        }

        let rows = storage
            .select_message_window(
                "r1",
                "c1",
                &MessageFilter {
                    limit: 50,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let seqs: Vec<i64> = rows.iter().map(|m| m.seq).collect();
        let expected: Vec<i64> = (1..=16).collect();
        assert_eq!(seqs, expected);

        // Concurrent duplicate publication_id returns 1x 201 Created and (N-1)x 200 OK
        // with a single persisted message & matching message+delivery room_events.
        let mut dup_handles = Vec::new();
        for i in 0..8 {
            let st = state.clone();
            dup_handles.push(tokio::spawn(async move {
                let body = PublishMessageBody {
                    publication_id: "pub-idempotent".into(),
                    content: "dedup body".into(),
                    mentioned_member_ids: vec!["a1".into()],
                    mentioned_group_ids: Vec::new(),
                    reply_to_message_id: None,
                    reply_to_message_seq: None,
                    capabilities: Vec::new(),
                };
                publish_internal(
                    st,
                    "c1".into(),
                    None,
                    body,
                    HeaderMap::new(),
                    format!("req-dup-{i}"),
                )
                .await
            }));
        }
        let mut created_cnt = 0usize;
        let mut ok_cnt = 0usize;
        for h in dup_handles {
            let resp = h.await.unwrap().expect("duplicate publish must succeed");
            match resp.status() {
                StatusCode::CREATED => created_cnt += 1,
                StatusCode::OK => ok_cnt += 1,
                other => panic!("unexpected status {other}"),
            }
        }
        assert_eq!(created_cnt, 1);
        assert_eq!(ok_cnt, 7);
        assert_eq!(storage.count_messages("r1", "c1").await.unwrap(), 17);
        let all_events = storage
            .list_room_events_after("r1", "c1", 0, 100)
            .await
            .unwrap();
        assert_eq!(
            all_events.iter().filter(|e| e.kind == "message").count(),
            17
        );
        assert_eq!(
            all_events.iter().filter(|e| e.kind == "delivery").count(),
            17
        );
    }

    #[tokio::test]
    async fn queue_clear_cancels_unfinished_deliveries_and_returns_cleared_message_queue() {
        use axum::body::Body;
        use axum::http::Request;
        use conflua_domain::models::{
            Channel, ChannelStatus, Member, Presence, Room, Session, WorkspaceKind,
        };
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db = dir.path().join("qclear_http.db");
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
                name: "general".into(),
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
                    name: "bot".into(),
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
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("s1".into()),
                    group_id: None,
                    name: "bot".into(),
                    initials: "BO".into(),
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

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();
        let _ = publish_internal(
            state.clone(),
            "c1".into(),
            None,
            PublishMessageBody {
                publication_id: "pub-q1".into(),
                content: "queued work".into(),
                mentioned_member_ids: vec!["a1".into()],
                mentioned_group_ids: vec![],
                reply_to_message_id: None,
                reply_to_message_seq: None,
                capabilities: vec![],
            },
            HeaderMap::new(),
            "req-q1".into(),
        )
        .await
        .unwrap();

        let app = crate::build_app(state);
        // Clear with default clear_codex=false
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/channel/c1/queue?member_id=a1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body["removedMessages"], 1);
        assert!(body.get("codexQueue").is_none());

        // Clear again with clear_codex=true returns codexQueue object
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/channel/c1/queue?clear_codex=true")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body["removedMessages"], 0);
        assert!(body["codexQueue"].is_object());
        assert_eq!(storage.count_messages("r1", "c1").await.unwrap(), 1);
    }

    #[tokio::test]
    async fn phase3_http_message_updates_search_delete_publication_and_queue_contracts() {
        use axum::body::Body;
        use axum::http::Request;
        use conflua_domain::models::{
            Channel, ChannelStatus, Member, MemberGroup, Presence, Room, Session, WorkspaceKind,
        };
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db = dir.path().join("phase3_http.db");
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
                name: "general".into(),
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
            .insert_member_group(&MemberGroup {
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
                    name: "bot1".into(),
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
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "Alice".into(),
                    initials: "A".into(),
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
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("s1".into()),
                    group_id: Some("g1".into()),
                    name: "Bot1".into(),
                    initials: "B1".into(),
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

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();
        let app = crate::build_app(state);

        let req_json = |method: &str, uri: &str, body: Option<Value>| {
            let mut builder = Request::builder().method(method).uri(uri);
            if body.is_some() {
                builder = builder.header("content-type", "application/json");
            }
            builder
                .body(match body {
                    Some(v) => Body::from(v.to_string()),
                    None => Body::empty(),
                })
                .unwrap()
        };

        // Publish 3 messages
        let resp1 = app
            .clone()
            .oneshot(req_json(
                "POST",
                "/api/channel/c1/message",
                Some(json!({
                    "publicationId": "p-1",
                    "content": "Alpha 50%_test ```py\nprint(1)\n```",
                    "mentionedMemberIds": ["a1"],
                })),
            ))
            .await
            .unwrap();
        assert_eq!(resp1.status(), StatusCode::CREATED);
        let m1: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp1.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let m1_id = m1["id"].as_str().unwrap().to_string();

        // Replay with different content -> 409 publication_id_conflict
        let conflict = app
            .clone()
            .oneshot(req_json(
                "POST",
                "/api/channel/c1/message",
                Some(json!({
                    "publicationId": "p-1",
                    "content": "Changed content",
                    "mentionedMemberIds": ["a1"],
                })),
            ))
            .await
            .unwrap();
        assert_eq!(conflict.status(), StatusCode::CONFLICT);
        let conflict_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(conflict.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(conflict_body["code"], "publication_id_conflict");

        let resp2 = app
            .clone()
            .oneshot(req_json(
                "POST",
                "/api/channel/c1/message",
                Some(json!({
                    "publicationId": "p-2",
                    "content": "Beta ![shot](/img/1.png)",
                    "mentionedGroupIds": ["g1"],
                    "replyToMessageSeq": 1,
                })),
            ))
            .await
            .unwrap();
        assert_eq!(resp2.status(), StatusCode::CREATED);
        let m2: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp2.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let m2_id = m2["id"].as_str().unwrap().to_string();

        // POST /message/updates returns bare JSON array, not {"messages": [...]}
        let upd = app
            .clone()
            .oneshot(req_json(
                "POST",
                "/api/channel/c1/message/updates",
                Some(json!({
                    "messageIds": [m2_id, m1_id],
                    "retainedIds": [m2_id],
                    "keyword": "50%_",
                })),
            ))
            .await
            .unwrap();
        assert_eq!(upd.status(), StatusCode::OK);
        let upd_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(upd.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(upd_body.is_array());
        let arr = upd_body.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["seq"], 1);
        assert_eq!(arr[1]["seq"], 2);

        // GET /message with structured filters + around_seq
        let search = app
            .clone()
            .oneshot(req_json(
                "GET",
                "/api/channel/c1/message?group_name=backend&has_image=true&has_reply=true",
                None,
            ))
            .await
            .unwrap();
        assert_eq!(search.status(), StatusCode::OK);
        let search_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(search.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(search_body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(search_body["messages"][0]["seq"], 2);

        // Mutually exclusive cursors -> 422 validation_error
        let bad_cursor = app
            .clone()
            .oneshot(req_json(
                "GET",
                "/api/channel/c1/message?before_seq=2&around_seq=1",
                None,
            ))
            .await
            .unwrap();
        assert_eq!(bad_cursor.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // GET /queue pagination & totalMessages
        let q_resp = app
            .clone()
            .oneshot(req_json("GET", "/api/channel/c1/queue?limit=1", None))
            .await
            .unwrap();
        assert_eq!(q_resp.status(), StatusCode::OK);
        let q_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(q_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(q_body["totalMessages"], 2);
        assert_eq!(q_body["hasMore"], true);
        assert_eq!(q_body["nextBeforeSeq"], 2);
        assert_eq!(q_body["messages"][0]["seq"], 2);

        // DELETE /message/{id} -> 204 No Content, then publication_cleared on replay & 404 on GET publication
        let del = app
            .clone()
            .oneshot(req_json(
                "DELETE",
                &format!("/api/channel/c1/message/{m1_id}"),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(del.status(), StatusCode::NO_CONTENT);

        let cleared_pub = app
            .clone()
            .oneshot(req_json(
                "POST",
                "/api/channel/c1/message",
                Some(json!({
                    "publicationId": "p-1",
                    "content": "Alpha 50%_test ```py\nprint(1)\n```",
                    "mentionedMemberIds": ["a1"],
                })),
            ))
            .await
            .unwrap();
        assert_eq!(cleared_pub.status(), StatusCode::CONFLICT);
        let cleared_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(cleared_pub.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(cleared_body["code"], "publication_cleared");

        let get_pub = app
            .clone()
            .oneshot(req_json("GET", "/api/channel/c1/publication/p-1", None))
            .await
            .unwrap();
        assert_eq!(get_pub.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn w4_parity_image_paths_caller_guard_publish_validations_and_codex_queue_clear() {
        use axum::body::Body;
        use axum::http::Request;
        use conflua_domain::models::{
            Channel, ChannelStatus, Member, MemberGroup, Presence, Room, Session, WorkspaceKind,
        };
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::sync::{Arc, Mutex};
        use tempfile::tempdir;
        use tower::ServiceExt;

        struct MockCodexAdapter {
            calls: Arc<Mutex<Vec<(String, String)>>>,
        }

        impl crate::ports::RuntimeAdapterPort for MockCodexAdapter {
            fn list_models<'a>(
                &'a self,
                _: &'a str,
                _: Option<&'a str>,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({"models": []})) })
            }
            fn list_sessions<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!([])) })
            }
            fn create_session<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
                _: Option<&'a str>,
                _: Option<&'a str>,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Err(DomainError::unavailable("runtime_unavailable", "no")) })
            }
            fn resume_session<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn interrupt_session<'a>(
                &'a self,
                _: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn close_session<'a>(
                &'a self,
                _: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn update_session_model<'a>(
                &'a self,
                _: &'a str,
                _: Option<&'a str>,
                _: Option<&'a str>,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn list_member_mcp<'a>(
                &'a self,
                _: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({"servers": []})) })
            }
            fn list_channel_skills<'a>(
                &'a self,
                _: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({"skills": []})) })
            }
            fn apply_codex_proxy<'a>(
                &'a self,
            ) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
                Box::pin(async { Ok(()) })
            }
            fn delete_codex_queued_submission<'a>(
                &'a self,
                session_id: &'a str,
                submission_id: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                self.calls
                    .lock()
                    .unwrap()
                    .push((session_id.to_string(), submission_id.to_string()));
                let sub = submission_id.to_string();
                Box::pin(async move {
                    match sub.as_str() {
                        "sub-ok" => Ok(json!({"deleted": true})),
                        "sub-miss" => Ok(json!({"deleted": false})),
                        "sub-rej" => Err(DomainError::conflict("queue_rejected", "rejected")),
                        _ => Err(DomainError::unavailable("codex_daemon_unavailable", "down")),
                    }
                })
            }
        }

        let dir = tempdir().unwrap();
        let db = dir.path().join("w4_messages.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();
        let room_id = "0SNR3A7P40ER1";
        let ch_id = "0SNR3A7P40EW8";

        storage
            .insert_room(&Room {
                id: room_id.into(),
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
                id: ch_id.into(),
                room_id: room_id.into(),
                name: "general".into(),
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
            .insert_member_group(&MemberGroup {
                id: "g1".into(),
                room_id: room_id.into(),
                channel_id: ch_id.into(),
                name: "Core".into(),
                parent_group_id: None,
                deleted_at: None,
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                room_id,
                &Session {
                    id: "sess-a1".into(),
                    name: "bot".into(),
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
                room_id,
                ch_id,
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
        storage
            .insert_member(
                room_id,
                ch_id,
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-a1".into()),
                    group_id: Some("g1".into()),
                    name: "Bot1".into(),
                    initials: "B1".into(),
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

        let mock_calls = Arc::new(Mutex::new(Vec::new()));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap()
        .with_runtime_adapter(Arc::new(MockCodexAdapter {
            calls: mock_calls.clone(),
        }));

        // Store a managed PNG image for P0-1 projection tests.
        let png_1x1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let stored_img = state
            .images
            .for_channel(ch_id)
            .unwrap()
            .save(room_id, png_1x1)
            .unwrap();
        let img_url = format!("/api/channel/{ch_id}/image/{}", stored_img.id);
        let expected_local_path = state
            .images
            .for_channel(ch_id)
            .unwrap()
            .read(room_id, &stored_img.id)
            .unwrap()
            .path
            .replace('\\', "/");

        let app = crate::build_app(state);

        let send =
            |method: &str, uri: &str, body: Option<Value>, extra_headers: &[(&str, &str)]| {
                let app = app.clone();
                let method = method.to_string();
                let uri = uri.to_string();
                let extra: Vec<(String, String)> = extra_headers
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                    .collect();
                async move {
                    let mut builder = Request::builder().method(method.as_str()).uri(&uri);
                    if body.is_some() {
                        builder = builder.header("content-type", "application/json");
                    }
                    for (k, v) in extra {
                        builder = builder.header(k.as_str(), v.as_str());
                    }
                    let resp = app
                        .oneshot(
                            builder
                                .body(match body {
                                    Some(v) => Body::from(v.to_string()),
                                    None => Body::empty(),
                                })
                                .unwrap(),
                        )
                        .await
                        .unwrap();
                    let st = resp.status();
                    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap();
                    let val = if bytes.is_empty() {
                        Value::Null
                    } else {
                        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                            panic!(
                                "expected JSON for {uri}, got {:?}",
                                String::from_utf8_lossy(&bytes)
                            )
                        })
                    };
                    (st, val)
                }
            };

        // P0-2: unjoined session rejected on collaborative endpoints, allowed on 4 read-only endpoints.
        for (method, uri, body) in [
            (
                "POST",
                format!("/api/channel/{ch_id}/message"),
                Some(
                    json!({"publicationId": "p_unjoined", "content": "hi", "mentionedMemberIds": ["a1"]}),
                ),
            ),
            ("GET", format!("/api/channel/{ch_id}/queue"), None),
            ("DELETE", format!("/api/channel/{ch_id}/queue"), None),
            (
                "GET",
                format!("/api/channel/{ch_id}/publication/p_none"),
                None,
            ),
        ] {
            let (st, val) = send(
                method,
                &uri,
                body,
                &[("X-Conflua-Session-Id", "sess-unknown")],
            )
            .await;
            assert_eq!(st, StatusCode::NOT_FOUND, "{method} {uri}");
            assert_eq!(val["code"], "session_not_joined");
        }
        let (st_ro, _) = send(
            "GET",
            &format!("/api/channel/{ch_id}/message"),
            None,
            &[("X-Conflua-Session-Id", "sess-unknown")],
        )
        .await;
        assert_eq!(st_ro, StatusCode::OK);

        // P1-1 / P1-2 / P1-3 / P1-4 publish validations
        // Unknown field -> 422
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"publicationId": "p_extra", "content": "hi", "mentionedMemberIds": ["a1"], "extra": 1})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "validation_error");

        // Missing publicationId -> 422
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"content": "hi", "mentionedMemberIds": ["a1"]})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "validation_error");

        // Invalid publicationId characters -> 422
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(
                json!({"publicationId": "bad pub!", "content": "hi", "mentionedMemberIds": ["a1"]}),
            ),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "validation_error");

        // Content too long -> 422 message_too_long
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"publicationId": "p_long", "content": "a".repeat(6001), "mentionedMemberIds": ["a1"]})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "message_too_long");

        // Human self-mention -> 422 self_recipient_forbidden
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"publicationId": "p_self", "content": "hi", "mentionedMemberIds": ["u1", "a1"]})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "self_recipient_forbidden");

        // Non-existent mentioned member -> 422 message_member_not_found
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"publicationId": "p_nomem", "content": "hi", "mentionedMemberIds": ["ghost"]})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "message_member_not_found");

        // Non-existent mentioned group -> 404 member_group_not_found
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"publicationId": "p_nogrp", "content": "hi", "mentionedGroupIds": ["ghost-grp"]})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(val["code"], "member_group_not_found");

        // Agent mentioning only self -> 422 no_other_recipients
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/member/a1/message"),
            Some(json!({"publicationId": "p_agent_self", "content": "hi", "mentionedMemberIds": ["a1"]})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "no_other_recipients");

        // Non-existent reply_to_message_seq / reply_to_message_id -> 422 reply_message_not_found
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"publicationId": "p_rseq", "content": "hi", "mentionedMemberIds": ["a1"], "replyToMessageSeq": 999})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "reply_message_not_found");

        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"publicationId": "p_rid", "content": "hi", "mentionedMemberIds": ["a1"], "replyToMessageId": "nonexistent"})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "reply_message_not_found");

        // Unmatched inline skill -> 422 validation_error
        let (st, val) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({"publicationId": "p_skill_bad", "content": "Run [Deploy](skill:deploy_v1)", "mentionedMemberIds": ["a1"]})),
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "validation_error");

        // Invalid X-Conflua-Image-Paths -> 422 validation_error
        let (st, val) = send(
            "GET",
            &format!("/api/channel/{ch_id}/message"),
            None,
            &[("X-Conflua-Image-Paths", "bogus")],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(val["code"], "validation_error");

        // Valid publish with snake_case body, duplicate capabilities, inline skill, and managed image + X-Conflua-Image-Paths: local
        let (st, created) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message"),
            Some(json!({
                "publication_id": "p_img_ok",
                "content": format!("Check ![pic]({img_url}) and [Deploy](skill:deploy_v1) and `![code]({img_url})`"),
                "mentioned_member_ids": ["a1"],
                "capabilities": [
                    {"type": "skill", "id": "deploy_v1", "name": "  Deploy  "},
                    {"type": "skill", "id": "deploy_v1", "name": "Dup"}
                ]
            })),
            &[("X-Conflua-Image-Paths", "local")],
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(created["capabilities"].as_array().unwrap().len(), 1);
        assert_eq!(created["capabilities"][0]["name"], "Deploy");
        assert!(created["content"]
            .as_str()
            .unwrap()
            .contains(&format!("![pic]({expected_local_path})")));
        assert!(created["content"]
            .as_str()
            .unwrap()
            .contains(&format!("`![code]({img_url})`")));
        // clientMessageId is UUIDv4
        let cmid = created["deliveries"][0]["clientMessageId"]
            .as_str()
            .unwrap();
        assert!(Uuid::parse_str(cmid).is_ok());

        let msg_id = created["id"].as_str().unwrap().to_string();

        // Check local image projection on GET /message, /message/by-seq/1, /message/{id}, /publication/{pub_id}, /queue, POST /message/updates (snake_case)
        for uri in [
            format!("/api/channel/{ch_id}/message/by-seq/1"),
            format!("/api/channel/{ch_id}/message/{msg_id}"),
            format!("/api/channel/{ch_id}/publication/p_img_ok"),
        ] {
            let (st, v) = send("GET", &uri, None, &[("X-Conflua-Image-Paths", "local")]).await;
            assert_eq!(st, StatusCode::OK, "{uri}");
            assert!(v["content"]
                .as_str()
                .unwrap()
                .contains(&format!("![pic]({expected_local_path})")));
        }

        let (st, upd) = send(
            "POST",
            &format!("/api/channel/{ch_id}/message/updates"),
            Some(json!({"message_ids": [msg_id]})),
            &[("X-Conflua-Image-Paths", "local")],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(upd[0]["content"]
            .as_str()
            .unwrap()
            .contains(&format!("![pic]({expected_local_path})")));

        let (st, q) = send(
            "GET",
            &format!("/api/channel/{ch_id}/queue"),
            None,
            &[("X-Conflua-Image-Paths", "local")],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(q["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains(&format!("![pic]({expected_local_path})")));

        // P1-8: by-seq/0 and by-seq/abc -> 422 validation_error; DELETE /queue unknown param -> 422
        for bad_uri in [
            format!("/api/channel/{ch_id}/message/by-seq/0"),
            format!("/api/channel/{ch_id}/message/by-seq/abc"),
        ] {
            let (st, v) = send("GET", &bad_uri, None, &[]).await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{bad_uri}");
            assert_eq!(v["code"], "validation_error");
        }
        let (st, v) = send(
            "DELETE",
            &format!("/api/channel/{ch_id}/queue?unknown=1"),
            None,
            &[],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(v["code"], "validation_error");

        // P1-6: DELETE /queue?clear_codex=true delegates to runtime_adapter.delete_codex_queued_submission
        let mut msg_loaded = storage
            .find_message(room_id, ch_id, &msg_id)
            .await
            .unwrap()
            .unwrap();
        let mut d = msg_loaded.deliveries.remove(0);
        d.status = DeliveryStatus::Queued;
        d.queued_submission_id = Some("sub-ok".into());
        d.queued_at = Some(Utc::now());
        storage.update_delivery(room_id, ch_id, &d).await.unwrap();

        let (st, q_clear) = send(
            "DELETE",
            &format!("/api/channel/{ch_id}/queue?clear_codex=1"),
            None,
            &[("X-Conflua-Session-Id", "sess-a1")],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(q_clear["removedMessages"], 1);
        assert_eq!(q_clear["codexQueue"]["deleted"], 1);
        assert_eq!(
            *mock_calls.lock().unwrap(),
            vec![("sess-a1".to_string(), "sub-ok".to_string())]
        );
    }

    #[tokio::test]
    async fn external_member_publish_pull_inbox_and_ack_contract() {
        use axum::body::{to_bytes, Body};
        use axum::http::Request;
        use conflua_domain::models::{
            Channel, ChannelStatus, HostingMode, Member, Presence, Room, Session, WorkspaceKind,
        };
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tempfile::tempdir;
        use tower::ServiceExt as _;

        use crate::ports::{NoopRuntimeAdapterPort, RuntimeAdapterPort};
        use crate::{build_app, AppConfig};

        struct WakeCountingAdapter {
            wakes: Arc<AtomicUsize>,
        }
        impl RuntimeAdapterPort for WakeCountingAdapter {
            fn wake_dispatcher(&self) {
                self.wakes.fetch_add(1, Ordering::SeqCst);
            }
            fn list_models<'a>(
                &'a self,
                runtime: &'a str,
                session_id: Option<&'a str>,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_models(runtime, session_id)
            }
            fn list_sessions<'a>(
                &'a self,
                runtime: &'a str,
                cwd: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_sessions(runtime, cwd)
            }
            fn create_session<'a>(
                &'a self,
                runtime: &'a str,
                cwd: &'a str,
                model: Option<&'a str>,
                effort: Option<&'a str>,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
            }
            fn resume_session<'a>(
                &'a self,
                session_id: &'a str,
                cwd: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.resume_session(session_id, cwd)
            }
            fn interrupt_session<'a>(
                &'a self,
                session_id: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.interrupt_session(session_id)
            }
            fn close_session<'a>(
                &'a self,
                session_id: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.close_session(session_id)
            }
            fn update_session_model<'a>(
                &'a self,
                session_id: &'a str,
                model: Option<&'a str>,
                reasoning_effort: Option<&'a str>,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
            }
            fn list_member_mcp<'a>(
                &'a self,
                session_id: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_member_mcp(session_id)
            }
            fn list_channel_skills<'a>(
                &'a self,
                cwd: &'a str,
            ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_channel_skills(cwd)
            }
            fn apply_codex_proxy<'a>(
                &'a self,
            ) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
                NoopRuntimeAdapterPort.apply_codex_proxy()
            }
        }

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("inbox.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 8).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        let room_id = "0SNR3A7P40ER9";
        let ch_id = "0SNR3A7P40EW9";
        let room = Room {
            id: room_id.into(),
            name: "room".into(),
            workspace_path: dir.path().to_string_lossy().to_string(),
            raw_workspace_path: dir.path().to_string_lossy().to_string(),
            description: String::new(),
            created_at: Some(now),
            archived_at: None,
            repository_key: None,
        };
        storage.insert_room(&room).await.unwrap();
        let ch = Channel {
            id: ch_id.into(),
            room_id: room_id.into(),
            name: "general".into(),
            description: String::new(),
            working_path: room.workspace_path.clone(),
            is_default: true,
            status: ChannelStatus::Active,
            workspace_kind: WorkspaceKind::Existing,
            branch: None,
            base_branch: None,
            base_commit: None,
            created_at: Some(now),
            archived_at: None,
        };
        storage.insert_channel(&ch).await.unwrap();

        let lead_sid = "0194f1c1-1111-7000-8000-000000000010";
        let worker_sid = "0194f1c1-1111-7000-8000-000000000011";
        for (sid, name) in [(lead_sid, "lead-sess"), (worker_sid, "worker-sess")] {
            storage
                .upsert_session(
                    room_id,
                    &Session {
                        id: sid.into(),
                        name: name.into(),
                        provider: "claude".into(),
                        runtime: "claude".into(),
                        model: None,
                        reasoning_effort: None,
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: false,
                    },
                )
                .await
                .unwrap();
        }
        storage
            .insert_member(
                room_id,
                ch_id,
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
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                room_id,
                ch_id,
                &Member {
                    id: "m_lead".into(),
                    kind: MemberKind::Agent,
                    session_id: Some(lead_sid.into()),
                    group_id: None,
                    name: "lead".into(),
                    initials: "LE".into(),
                    presence: Presence::Available,
                    activity: "外部会话".into(),
                    activity_source: "claude".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: HostingMode::External,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                room_id,
                ch_id,
                &Member {
                    id: "m_worker".into(),
                    kind: MemberKind::Agent,
                    session_id: Some(worker_sid.into()),
                    group_id: None,
                    name: "worker".into(),
                    initials: "WO".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "claude".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let wakes = Arc::new(AtomicUsize::new(0));
        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap()
        .with_runtime_adapter(Arc::new(WakeCountingAdapter {
            wakes: Arc::clone(&wakes),
        }));
        let png_1x1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let stored_img = state
            .images
            .for_channel(ch_id)
            .unwrap()
            .save(room_id, png_1x1)
            .unwrap();
        let expected_local_path = stored_img.path.replace('\\', "/");
        let app = build_app(state.clone());

        let send =
            |method: &'static str, uri: &str, body: Option<Value>, headers: &[(&str, &str)]| {
                let app = app.clone();
                let uri = uri.to_string();
                let hdrs: Vec<(String, String)> = headers
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                    .collect();
                async move {
                    let mut req = Request::builder().method(method).uri(&uri);
                    for (k, v) in hdrs {
                        req = req.header(&k, &v);
                    }
                    let raw = match body {
                        Some(v) => {
                            req = req.header("content-type", "application/json");
                            Body::from(serde_json::to_vec(&v).unwrap())
                        }
                        None => Body::empty(),
                    };
                    let resp = app.oneshot(req.body(raw).unwrap()).await.unwrap();
                    let st = resp.status();
                    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
                    let val = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
                    (st, val)
                }
            };

        // 1. Worker publishes to external lead -> Pull/Queued delivery, zero dispatcher wake.
        let img_url = format!("/api/channel/{ch_id}/image/{}", stored_img.id);
        let (st, pub_res) = send(
            "POST",
            &format!("/api/channel/{ch_id}/member/m_worker/message"),
            Some(json!({
                "publicationId": "pub-ext-1",
                "content": format!("done ![shot]({img_url})"),
                "mentionedMemberIds": ["m_lead"],
            })),
            &[("X-Conflua-Session-Id", worker_sid)],
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(wakes.load(Ordering::SeqCst), 0);
        assert_eq!(pub_res["deliveries"][0]["deliveryMode"], "pull");
        assert_eq!(pub_res["deliveries"][0]["status"], "queued");
        let did = pub_res["deliveries"][0]["id"].as_str().unwrap().to_string();

        // 2. Caller session mismatch -> 403 inbox_member_mismatch.
        let (st, err) = send(
            "GET",
            &format!("/api/channel/{ch_id}/member/m_lead/inbox"),
            None,
            &[("X-Conflua-Session-Id", worker_sid)],
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        assert_eq!(err["code"], "inbox_member_mismatch");

        // 3. Lead pulls inbox with X-Conflua-Image-Paths: local -> projects path and marks external seen.
        let (st, inbox) = send(
            "GET",
            &format!("/api/channel/{ch_id}/member/m_lead/inbox"),
            None,
            &[
                ("X-Conflua-Session-Id", lead_sid),
                ("X-Conflua-Image-Paths", "local"),
            ],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(inbox["channelId"], ch_id);
        assert_eq!(inbox["memberId"], "m_lead");
        assert_eq!(inbox["hasMore"], false);
        assert_eq!(inbox["items"].as_array().unwrap().len(), 1);
        assert_eq!(inbox["items"][0]["deliveryId"], did);
        assert_eq!(inbox["items"][0]["status"], "queued");
        assert_eq!(inbox["items"][0]["deliveryMode"], "pull");
        assert!(inbox["items"][0]["message"]["content"]
            .as_str()
            .unwrap()
            .contains(&expected_local_path));
        assert!(state.external_sessions.is_recently_active(lead_sid));

        // 4. Empty ack -> 422 validation_error; valid ack -> 200 idempotent.
        let (st, err) = send(
            "POST",
            &format!("/api/channel/{ch_id}/member/m_lead/inbox/ack"),
            Some(json!({})),
            &[("X-Conflua-Session-Id", lead_sid)],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, ack1) = send(
            "POST",
            &format!("/api/channel/{ch_id}/member/m_lead/inbox/ack"),
            Some(json!({ "deliveryIds": [did] })),
            &[("X-Conflua-Session-Id", lead_sid)],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(ack1["ackedCount"], 1);

        let (st, ack2) = send(
            "POST",
            &format!("/api/channel/{ch_id}/member/m_lead/inbox/ack"),
            Some(json!({ "delivery_ids": [did] })),
            &[("X-Conflua-Session-Id", lead_sid)],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(ack2["ackedCount"], 0);

        // 5. Archived channel allows GET /inbox?include_acked=true, rejects POST /inbox/ack with 409.
        let mut archived = ch.clone();
        archived.status = ChannelStatus::Archived;
        archived.archived_at = Some(Utc::now());
        storage.update_channel(&archived).await.unwrap();

        let (st, ro_inbox) = send(
            "GET",
            &format!("/api/channel/{ch_id}/member/m_lead/inbox?include_acked=true"),
            None,
            &[("X-Conflua-Session-Id", lead_sid)],
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(ro_inbox["items"].as_array().unwrap().len(), 1);
        assert_eq!(ro_inbox["items"][0]["status"], "received");

        let (st, arch_err) = send(
            "POST",
            &format!("/api/channel/{ch_id}/member/m_lead/inbox/ack"),
            Some(json!({ "upToSeq": 1 })),
            &[("X-Conflua-Session-Id", lead_sid)],
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(arch_err["code"], "channel_archived");
    }
}
