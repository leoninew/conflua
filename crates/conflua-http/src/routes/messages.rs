use axum::extract::{Extension, Path, Query, RawQuery, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    expand_group_subtrees, CapabilityReference, Delivery, DeliveryStatus, MemberGroup, MemberKind,
    Message, MessageGroupMention,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::{
    validate_publication_replay, MessageFilter, MessageSearchFilter, PublicationRecord,
    PublishOutcome,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::error::{get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::state::AppState;

const MAX_UPDATES_IDS: usize = 200;
const MAX_KEYWORD_LENGTH: usize = 200;

fn default_limit_50() -> i64 {
    50
}

fn validation_error(message: impl Into<String>) -> DomainError {
    DomainError::invalid_input("validation_error", message)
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
                if !val.is_empty() {
                    member_id = Some(val);
                }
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
                if !val.trim().is_empty() {
                    sf.created_after = Some(parse_datetime_query(&val)?);
                }
            }
            "before" | "until" => {
                if !val.trim().is_empty() {
                    sf.created_before = Some(parse_datetime_query(&val)?);
                }
            }
            "seq_min" => {
                if !val.trim().is_empty() {
                    sf.seq_min = Some(parse_pos_i64(&val)?);
                }
            }
            "seq_max" => {
                if !val.trim().is_empty() {
                    sf.seq_max = Some(parse_pos_i64(&val)?);
                }
            }
            "has_reply" => {
                if !val.trim().is_empty() {
                    sf.has_reply = Some(parse_bool_query(&val)?);
                }
            }
            "has_code" => {
                if !val.trim().is_empty() {
                    sf.has_code = Some(parse_bool_query(&val)?);
                }
            }
            "has_image" => {
                if !val.trim().is_empty() {
                    sf.has_image = Some(parse_bool_query(&val)?);
                }
            }
            "before_seq" => {
                if !val.trim().is_empty() {
                    before_seq = Some(parse_pos_i64(&val)?);
                }
            }
            "after_seq" => {
                if !val.trim().is_empty() {
                    after_seq = Some(parse_pos_i64(&val)?);
                }
            }
            "around_seq" => {
                if !val.trim().is_empty() {
                    around_seq = Some(parse_pos_i64(&val)?);
                }
            }
            "limit" if !val.trim().is_empty() => {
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

fn dedup_preserve_order(values: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(values.len());
    for v in values {
        if seen.insert(v.clone()) {
            out.push(v);
        }
    }
    out
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PublishMessageBody {
    publication_id: Option<String>,
    content: String,
    #[serde(default)]
    mentioned_member_ids: Vec<String>,
    #[serde(default)]
    mentioned_group_ids: Vec<String>,
    reply_to_message_id: Option<String>,
    reply_to_message_seq: Option<i64>,
    #[serde(default)]
    capabilities: Vec<CapabilityReference>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MessageUpdatesBody {
    message_ids: Vec<String>,
    #[serde(default)]
    retained_ids: Vec<String>,
    #[serde(default)]
    member_id: Option<String>,
    #[serde(default)]
    keyword: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QueueClearQuery {
    member_id: Option<String>,
    #[serde(default)]
    clear_codex: bool,
}

async fn list_messages(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    RawQuery(raw_qs): RawQuery,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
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

    let page = if let Some(around) = query.around_seq {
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
    rid: String,
) -> AppResult {
    if body.content.contains('\0') {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    let content = body.content.trim().to_string();
    if content.is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input("message_empty", "消息内容不能为空"),
            rid,
        ));
    }
    if body.reply_to_message_id.is_some() && body.reply_to_message_seq.is_some() {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    let mentioned_member_ids = dedup_preserve_order(body.mentioned_member_ids);
    let mentioned_group_ids = dedup_preserve_order(body.mentioned_group_ids);
    if mentioned_member_ids.is_empty() && mentioned_group_ids.is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input(
                "message_targets_required",
                "消息至少需要直接提及一个成员或分组",
            ),
            rid,
        ));
    }

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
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
                    DomainError::not_found("member_not_found", "成员不存在"),
                    rid.clone(),
                )
            })?,
        None => members
            .iter()
            .find(|m| m.kind == MemberKind::Human)
            .cloned()
            .ok_or_else(|| {
                AppError::new(
                    DomainError::not_found("member_not_found", "成员不存在"),
                    rid.clone(),
                )
            })?,
    };

    let reply_to_message_id = if let Some(seq) = body.reply_to_message_seq {
        let target = state
            .storage
            .find_message_by_seq(&ch.room_id, &ch.id, seq)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
            .ok_or_else(|| {
                AppError::new(
                    DomainError::not_found("message_not_found", "引用消息不存在"),
                    rid.clone(),
                )
            })?;
        Some(target.id)
    } else {
        body.reply_to_message_id
    };

    // Idempotent publication lookup (including cleared/deleted guard & payload conflict check)
    if let Some(pub_id) = body.publication_id.as_deref() {
        if let Some(record) = state
            .storage
            .find_publication_state(&ch.room_id, &ch.id, &sender.id, pub_id)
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
                PublicationRecord::Active(existing) => {
                    validate_publication_replay(
                        &existing,
                        &content,
                        &mentioned_member_ids,
                        &mentioned_group_ids,
                        reply_to_message_id.as_deref(),
                        &body.capabilities,
                    )
                    .map_err(|e| AppError::new(e, rid))?;
                    return Ok((StatusCode::OK, Json(*existing)).into_response());
                }
            }
        }
    }

    // Expand group mentions to recipients
    let groups = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let groups_by_id: HashMap<String, MemberGroup> =
        groups.into_iter().map(|g| (g.id.clone(), g)).collect();
    let mut group_mentions = Vec::new();
    for gid in &mentioned_group_ids {
        if let Some(g) = groups_by_id.get(gid) {
            group_mentions.push(MessageGroupMention {
                group_id: g.id.clone(),
                name: g.name.clone(),
            });
        }
    }
    let expanded_groups = expand_group_subtrees(&groups_by_id, &mentioned_group_ids);

    let mut recipient_set = HashSet::new();
    let mut recipient_ids = Vec::new();
    let is_eligible_recipient = |m: &&conflua_domain::models::Member| {
        m.id != sender.id && (m.kind == MemberKind::Human || m.session_id.is_some())
    };
    for mid in &mentioned_member_ids {
        if let Some(target) = members
            .iter()
            .find(|m| &m.id == mid && is_eligible_recipient(m))
        {
            if recipient_set.insert(target.id.clone()) {
                recipient_ids.push(target.id.clone());
            }
        }
    }
    for m in &members {
        if let Some(gid) = &m.group_id {
            if expanded_groups.contains(gid)
                && is_eligible_recipient(&m)
                && recipient_set.insert(m.id.clone())
            {
                recipient_ids.push(m.id.clone());
            }
        }
    }
    if recipient_ids.is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input("no_recipients", "没有可用的接收成员"),
            rid,
        ));
    }

    let now = Utc::now();
    let msg_id = new_tsid();
    let mut deliveries = Vec::new();
    for rid_member in &recipient_ids {
        if let Some(target) = members.iter().find(|m| &m.id == rid_member) {
            if target.kind == MemberKind::Agent {
                if let Some(sess_id) = &target.session_id {
                    deliveries.push(Delivery {
                        id: new_tsid(),
                        target_member_id: target.id.clone(),
                        target_session_id: sess_id.clone(),
                        client_message_id: new_tsid(),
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
                    });
                }
            }
        }
    }

    let mut message = Message {
        id: msg_id,
        publication_id: body.publication_id,
        seq: 0,
        sender_id: sender.id,
        sender_name: sender.name,
        content,
        capabilities: body.capabilities,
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
        .publish_message_atomic(&ch.room_id, &ch.id, &mut message)
        .await
        .map_err(|e| AppError::new(e, rid))?
    {
        PublishOutcome::Existing(existing) => Ok((StatusCode::OK, Json(existing)).into_response()),
        PublishOutcome::Created(created) => {
            if !created.deliveries.is_empty() {
                state.runtime_adapter.wake_dispatcher();
            }
            Ok((StatusCode::CREATED, Json(created)).into_response())
        }
    }
}

async fn publish_as_human(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<PublishMessageBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    publish_internal(state, channel_id, None, body, rid).await
}

async fn publish_as_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<PublishMessageBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    publish_internal(state, channel_id, Some(member_id), body, rid).await
}

async fn get_message(
    State(state): State<AppState>,
    Path((channel_id, message_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let msg = state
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
    Ok(Json(msg).into_response())
}

async fn get_message_by_seq(
    State(state): State<AppState>,
    Path((channel_id, seq)): Path<(String, i64)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let msg = state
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
    Ok(Json(msg).into_response())
}

async fn delete_message(
    State(state): State<AppState>,
    Path((channel_id, message_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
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
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<MessageUpdatesBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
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

    let messages = state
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
    Ok(Json(messages).into_response())
}

async fn get_publication_internal(
    state: AppState,
    channel_id: String,
    member_id: Option<String>,
    publication_id: String,
    rid: String,
) -> AppResult {
    let ch = state
        .storage
        .get_channel(&channel_id)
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
                    DomainError::not_found("member_not_found", "成员不存在"),
                    rid.clone(),
                )
            })?,
        None => members
            .into_iter()
            .find(|m| m.kind == MemberKind::Human)
            .map(|m| m.id)
            .ok_or_else(|| {
                AppError::new(
                    DomainError::not_found("member_not_found", "成员不存在"),
                    rid.clone(),
                )
            })?,
    };
    let msg = state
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
    Ok(Json(msg).into_response())
}

async fn get_publication_human(
    State(state): State<AppState>,
    Path((channel_id, publication_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    get_publication_internal(state, channel_id, None, publication_id, rid).await
}

async fn get_publication_member(
    State(state): State<AppState>,
    Path((channel_id, member_id, publication_id)): Path<(String, String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    get_publication_internal(state, channel_id, Some(member_id), publication_id, rid).await
}

async fn queue_list(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Query(raw): Query<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let member_id = match raw.get("member_id") {
        Some(v) if v.contains('\0') => {
            return Err(AppError::new(validation_error("Validation error"), rid));
        }
        Some(v) if !v.is_empty() => Some(v.clone()),
        _ => None,
    };
    let before_seq = match raw.get("before_seq").filter(|s| !s.trim().is_empty()) {
        Some(v) => Some(parse_pos_i64(v).map_err(|e| AppError::new(e, rid.clone()))?),
        None => None,
    };
    let limit = match raw.get("limit").filter(|s| !s.trim().is_empty()) {
        Some(v) => {
            let n = v
                .trim()
                .parse::<i64>()
                .map_err(|_| AppError::new(validation_error("Validation error"), rid.clone()))?;
            if !(1..=200).contains(&n) {
                return Err(AppError::new(validation_error("Validation error"), rid));
            }
            n
        }
        None => default_limit_50(),
    };

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(ref mid) = member_id {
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
    let page = state
        .storage
        .select_active_queue_page(&ch.room_id, &ch.id, member_id.as_deref(), before_seq, limit)
        .await
        .map_err(|e| AppError::new(e, rid))?;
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
    use conflua_runtimes::codex::rpc::CodexStdioClient;
    use conflua_runtimes::process::https_proxy_overrides;
    use conflua_runtimes::traits::RuntimeError;
    use std::time::Duration;

    let mut deleted = 0u64;
    let mut not_found = 0u64;
    let mut rejected = 0u64;
    let mut unknown = 0u64;
    let mut without_receipt = 0u64;

    let mut remote_targets: Vec<(&str, &str)> = Vec::new();
    for (session_id, submission_id) in targets {
        match submission_id.as_deref().filter(|s| !s.is_empty()) {
            Some(sub_id) => remote_targets.push((session_id.as_str(), sub_id)),
            None => without_receipt += 1,
        }
    }

    if !remote_targets.is_empty() {
        let prefs = state.preferences.load().unwrap_or_default();
        let codex_prefs = prefs.agents.and_then(|a| a.codex);
        let codex_path = codex_prefs
            .as_ref()
            .and_then(|c| c.path.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("codex")
            .to_string();
        let proxy = codex_prefs
            .as_ref()
            .and_then(|c| c.https_proxy.as_deref())
            .map(str::trim)
            .unwrap_or("");
        let env = https_proxy_overrides(proxy);
        let env_opt = (!env.is_empty()).then_some(&env);
        let command = vec![
            codex_path,
            "app-server".to_string(),
            "--listen".to_string(),
            "stdio://".to_string(),
        ];

        match CodexStdioClient::spawn(&command, Duration::from_secs(15), env_opt, None).await {
            Ok(client) => {
                let init_ok = client
                    .call(
                        "initialize",
                        json!({
                            "clientInfo": {
                                "name": "conflua",
                                "version": state.config.version,
                            }
                        }),
                    )
                    .await
                    .is_ok()
                    && client.notify("initialized", json!({})).await.is_ok();
                if !init_ok {
                    unknown += remote_targets.len() as u64;
                } else {
                    for (session_id, sub_id) in remote_targets {
                        match client
                            .call(
                                "thread/queue/delete",
                                json!({
                                    "threadId": session_id,
                                    "queuedSubmissionId": sub_id,
                                }),
                            )
                            .await
                        {
                            Ok(res) => match res.get("deleted").and_then(Value::as_bool) {
                                Some(true) => deleted += 1,
                                Some(false) => not_found += 1,
                                None => unknown += 1,
                            },
                            Err(RuntimeError::RpcRejected { .. }) => rejected += 1,
                            Err(_) => unknown += 1,
                        }
                    }
                }
                client.close().await;
            }
            Err(_) => {
                unknown += remote_targets.len() as u64;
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
    Query(query): Query<QueueClearQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if let Some(ref mid) = query.member_id {
        if mid.contains('\0') {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
    }
    let ch = state
        .storage
        .get_channel(&channel_id)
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
        .cancel_unfinished_deliveries_for_channel(
            &ch.room_id,
            &ch.id,
            query.member_id.as_deref(),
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
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let exists = state
        .storage
        .find_message(&ch.room_id, &ch.id, &message_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if exists.is_none() {
        return Err(AppError::new(
            DomainError::not_found("message_not_found", "消息不存在"),
            rid,
        ));
    }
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
        };
        let session = conflua_domain::models::Session {
            id: "sess-a1".into(),
            name: "bot session".into(),
            provider: "codex".into(),
            runtime: "codex".into(),
            presence: Presence::Available,
            model: None,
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
                publication_id: Some("pub-unbound".into()),
                content: "should fail".into(),
                mentioned_member_ids: vec!["a_unbound".into()],
                mentioned_group_ids: Vec::new(),
                reply_to_message_id: None,
                reply_to_message_seq: None,
                capabilities: Vec::new(),
            },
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
                    publication_id: Some(format!("pub-{i}")),
                    content: format!("msg-{i}"),
                    mentioned_member_ids: vec!["a1".into()],
                    mentioned_group_ids: Vec::new(),
                    reply_to_message_id: None,
                    reply_to_message_seq: None,
                    capabilities: Vec::new(),
                };
                publish_internal(st, "c1".into(), None, body, format!("req-{i}")).await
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
        // with a single persisted message & room_event.
        let mut dup_handles = Vec::new();
        for i in 0..8 {
            let st = state.clone();
            dup_handles.push(tokio::spawn(async move {
                let body = PublishMessageBody {
                    publication_id: Some("pub-idempotent".into()),
                    content: "dedup body".into(),
                    mentioned_member_ids: vec!["a1".into()],
                    mentioned_group_ids: Vec::new(),
                    reply_to_message_id: None,
                    reply_to_message_seq: None,
                    capabilities: Vec::new(),
                };
                publish_internal(st, "c1".into(), None, body, format!("req-dup-{i}")).await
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
        assert_eq!(
            storage
                .list_room_events_after("r1", "c1", 0, 50)
                .await
                .unwrap()
                .len(),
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
                publication_id: Some("pub-q1".into()),
                content: "queued work".into(),
                mentioned_member_ids: vec!["a1".into()],
                mentioned_group_ids: vec![],
                reply_to_message_id: None,
                reply_to_message_seq: None,
                capabilities: vec![],
            },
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
}
