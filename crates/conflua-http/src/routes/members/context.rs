use axum::extract::{Extension, Path, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::MemberContextQuery;
use conflua_domain::tsid::new_tsid;
use conflua_storage::MessageFilter;
use serde_json::{json, Value};

use crate::error::{
    get_req_id, project_messages_images, validate_caller_session, AppError, AppResult,
    ImagePathMode, JsonBody, RequestId,
};
use crate::state::AppState;

use super::*;

pub(super) async fn member_catalog(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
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
    let room = state
        .storage
        .get_room(&ch.room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let target = members.iter().find(|m| m.id == member_id).ok_or_else(|| {
        AppError::new(
            DomainError::not_found("member_not_found", "聊天室成员不存在"),
            rid,
        )
    })?;
    let catalog_members: Vec<Value> = members
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "kind": m.kind,
                "name": m.name,
                "groupId": m.group_id,
            })
        })
        .collect();
    let working_path = if ch.working_path.is_empty() {
        room.workspace_path.clone()
    } else {
        ch.working_path
    };
    Ok(Json(json!({
        "channelId": ch.id,
        "workingPath": working_path,
        "roomId": room.id,
        "roomName": room.name,
        "roomDescription": room.description,
        "workspacePath": room.workspace_path,
        "memberId": target.id,
        "members": catalog_members,
    }))
    .into_response())
}

pub(super) async fn member_context(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<ContextBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;

    let message_id = validate_optional_reference_id(body.message_id)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(seq) = body.message_seq {
        if seq < 1 {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
    }
    let keyword = match body.keyword {
        None => None,
        Some(raw) => {
            if raw.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 200 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Keyword cannot be blank"),
                    rid,
                ));
            }
            Some(trimmed.to_string())
        }
    };
    if let Some(seq) = body.before_seq {
        if seq < 1 {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
    }
    if let Some(seq) = body.after_seq {
        if seq < 0 {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
    }
    if !(1..=200).contains(&body.limit) {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    if message_id.is_some() && body.message_seq.is_some() {
        return Err(AppError::new(
            DomainError::invalid_input(
                "validation_error",
                "Choose either message_id or message_seq",
            ),
            rid,
        ));
    }
    if (message_id.is_some() || body.message_seq.is_some())
        && (keyword.is_some() || body.before_seq.is_some() || body.after_seq.is_some())
    {
        return Err(AppError::new(
            DomainError::invalid_input(
                "validation_error",
                "Single message lookup cannot include filters or cursors",
            ),
            rid,
        ));
    }
    if body.before_seq.is_some() && body.after_seq.is_some() {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Choose one pagination direction"),
            rid,
        ));
    }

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
    let active = state
        .storage
        .find_member(&ch.room_id, &ch.id, &member_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if active.is_none() {
        return Err(AppError::new(
            DomainError::not_found("member_not_found", "聊天室成员不存在"),
            rid,
        ));
    }

    let forward = body.after_seq.is_some();
    let (mut messages, more, resolved_message_id) = if let Some(ref mid) = message_id {
        let found = state
            .storage
            .find_message(&ch.room_id, &ch.id, mid)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
            .filter(|m| {
                m.sender_id == member_id || m.recipient_ids.iter().any(|r| r == &member_id)
            });
        let Some(msg) = found else {
            return Err(AppError::new(
                DomainError::not_found("message_not_visible", "消息不存在或不在查阅范围内"),
                rid,
            ));
        };
        let resolved_id = msg.id.clone();
        (vec![msg], false, Some(resolved_id))
    } else if let Some(seq) = body.message_seq {
        let found = state
            .storage
            .find_message_by_seq(&ch.room_id, &ch.id, seq)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
            .filter(|m| {
                m.sender_id == member_id || m.recipient_ids.iter().any(|r| r == &member_id)
            });
        let Some(msg) = found else {
            return Err(AppError::new(
                DomainError::not_found("message_not_visible", "消息不存在或不在查阅范围内"),
                rid,
            ));
        };
        let resolved_id = msg.id.clone();
        (vec![msg], false, Some(resolved_id))
    } else {
        let page = state
            .storage
            .select_message_window_page(
                &ch.room_id,
                &ch.id,
                &MessageFilter {
                    member_id: Some(member_id.clone()),
                    keyword: keyword.clone(),
                    before_seq: body.before_seq,
                    after_seq: body.after_seq,
                    limit: body.limit,
                    ..Default::default()
                },
                forward,
            )
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        let more = if forward {
            page.has_newer
        } else {
            page.has_more
        };
        (page.messages, more, None)
    };

    let query_id = if !messages.is_empty() {
        let qid = new_tsid();
        let msg_ids: Vec<String> = messages.iter().map(|m| m.id.clone()).collect();
        state
            .storage
            .record_context_query(&MemberContextQuery {
                id: qid.clone(),
                room_id: ch.room_id.clone(),
                channel_id: ch.id.clone(),
                member_id: member_id.clone(),
                message_id: resolved_message_id,
                keyword,
                before_seq: body.before_seq,
                after_seq: body.after_seq,
                page_limit: body.limit,
                provided_at: Utc::now(),
                message_ids: msg_ids,
            })
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        Some(qid)
    } else {
        None
    };

    project_messages_images(&state, &ch.room_id, &ch.id, &mut messages, image_mode).await;

    let next_before_seq = if more && !forward {
        messages.first().map(|m| m.seq)
    } else {
        None
    };
    let next_after_seq = if more && forward {
        messages.last().map(|m| m.seq)
    } else {
        None
    };
    let context_messages: Vec<Value> = messages.iter().map(context_message_json).collect();

    Ok(Json(json!({
        "queryId": query_id,
        "messages": context_messages,
        "hasMore": more,
        "nextBeforeSeq": next_before_seq,
        "nextAfterSeq": next_after_seq,
    }))
    .into_response())
}
