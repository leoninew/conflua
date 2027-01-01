use axum::extract::{Extension, Path, RawQuery, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{
    get_req_id, project_contents_images, project_messages_images, validate_caller_session,
    AppError, AppResult, ImagePathMode, JsonBody, RequestId,
};
use crate::state::AppState;

use super::*;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AckInboxBody {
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

pub(super) async fn queue_list(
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

pub(super) async fn queue_clear(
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

pub(super) async fn queue_delete(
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

pub(super) async fn get_member_inbox(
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

pub(super) async fn ack_member_inbox(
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
