use axum::extract::{Extension, Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_storage::{MessageFilter, MessageSearchFilter};
use serde::Deserialize;
use serde_json::json;

use crate::error::{
    get_req_id, normalize_source_channel_id, project_message_images, project_messages_images,
    validate_caller_session, AppError, AppResult, ImagePathMode, JsonBody, RequestId,
};
use crate::state::AppState;

use super::*;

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
pub(super) struct MessageUpdatesBody {
    #[serde(alias = "message_ids")]
    message_ids: Vec<String>,
    #[serde(default, alias = "retained_ids")]
    retained_ids: Vec<String>,
    #[serde(default, alias = "member_id")]
    member_id: Option<String>,
    #[serde(default)]
    keyword: Option<String>,
}

pub(super) async fn list_messages(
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

pub(super) async fn get_message(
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

pub(super) async fn get_message_by_seq(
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

pub(super) async fn delete_message(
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

pub(super) async fn message_updates(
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

fn parse_source_channel_query(raw_qs: Option<&str>) -> Result<Option<String>, DomainError> {
    let mut found: Option<String> = None;
    for (k, v) in url::form_urlencoded::parse(raw_qs.unwrap_or("").as_bytes()) {
        if k == "sourceChannelId" || k == "source_channel_id" {
            let normalized = normalize_source_channel_id(Some(v.as_ref()))?
                .ok_or_else(|| validation_error("Validation error"))?;
            if let Some(ref prev) = found {
                if prev != &normalized {
                    return Err(validation_error("Validation error"));
                }
            } else {
                found = Some(normalized);
            }
        }
    }
    Ok(found)
}

async fn get_publication_internal(
    state: AppState,
    channel_id: String,
    member_id: Option<String>,
    publication_id: String,
    raw_qs: Option<String>,
    headers: HeaderMap,
    rid: String,
) -> AppResult {
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let source_channel_id =
        parse_source_channel_query(raw_qs.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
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
    let (_sender_channel_id, _sender_channel_name, sender) = resolve_message_sender(
        &state,
        &headers,
        &ch,
        &members,
        member_id.as_deref(),
        source_channel_id.as_deref(),
    )
    .await
    .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut msg = state
        .storage
        .find_publication(&ch.room_id, &ch.id, &sender.id, &publication_id)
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

pub(super) async fn get_publication_human(
    State(state): State<AppState>,
    Path((channel_id, publication_id)): Path<(String, String)>,
    RawQuery(raw_qs): RawQuery,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    get_publication_internal(
        state,
        channel_id,
        None,
        publication_id,
        raw_qs,
        headers,
        rid,
    )
    .await
}

pub(super) async fn get_publication_member(
    State(state): State<AppState>,
    Path((channel_id, member_id, publication_id)): Path<(String, String, String)>,
    RawQuery(raw_qs): RawQuery,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    get_publication_internal(
        state,
        channel_id,
        Some(member_id),
        publication_id,
        raw_qs,
        headers,
        rid,
    )
    .await
}
