use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::markdown::inline_skills;
use conflua_domain::models::{
    dedup_preserve_order, expand_group_subtrees, normalize_blank_text,
    validate_and_normalize_capabilities, validate_member_tree, CapabilityReference, Delivery,
    DeliveryMode, DeliveryStatus, DirectMessageMeta, HostingMode, MemberGroup, MemberKind, Message,
    MessageGroupMention,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::{validate_publication_replay, PublicationRecord, PublishOutcome};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

use crate::error::{
    get_req_id, project_message_images, AppError, AppResult, ImagePathMode, JsonBody, RequestId,
};
use crate::state::AppState;

use super::*;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PublishMessageBody {
    #[serde(alias = "publication_id")]
    pub(super) publication_id: String,
    pub(super) content: String,
    #[serde(default, alias = "mentioned_member_ids")]
    pub(super) mentioned_member_ids: Vec<String>,
    #[serde(default, alias = "mentioned_group_ids")]
    pub(super) mentioned_group_ids: Vec<String>,
    #[serde(default, alias = "reply_to_message_id")]
    pub(super) reply_to_message_id: Option<String>,
    #[serde(default, alias = "reply_to_message_seq")]
    pub(super) reply_to_message_seq: Option<i64>,
    #[serde(default, alias = "source_channel_id")]
    pub(super) source_channel_id: Option<String>,
    #[serde(default)]
    pub(super) capabilities: Vec<CapabilityReference>,
}

pub(super) async fn publish_internal(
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

    let room = state
        .storage
        .get_room(&ch.room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let has_session_header = headers
        .get("x-conflua-session-id")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.trim().is_empty());
    if room.is_direct() && has_session_header {
        return Err(AppError::new(
            DomainError::conflict(
                "direct_channel_publish_not_needed",
                "直聊模式回复会自动流式展示并落库，无需调用 message_publish 向当前直聊频道发消息",
            ),
            rid,
        ));
    }

    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let (sender_channel_id, sender_channel_name, sender) = resolve_message_sender(
        &state,
        &headers,
        &ch,
        &members,
        as_member_id.as_deref(),
        body.source_channel_id.as_deref(),
    )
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

    let sender_session_lower = sender
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let mention_set: HashSet<&str> = mentioned_member_ids.iter().map(String::as_str).collect();
    let recipient_ids: Vec<String> = members
        .iter()
        .filter(|m| {
            let same_session = sender_session_lower.as_deref().is_some_and(|s| {
                m.session_id
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|ms| ms.eq_ignore_ascii_case(s))
            });
            m.id != sender.id
                && !same_session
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

    let (msg_sender_channel_id, msg_sender_channel_name) = if sender_channel_id != ch.id {
        (Some(sender_channel_id), Some(sender_channel_name))
    } else {
        (None, None)
    };
    let direct_meta = if sender.kind == MemberKind::Agent {
        sender
            .session_id
            .as_deref()
            .and_then(|session_id| {
                state
                    .runtime_adapter
                    .terminal_hub()
                    .and_then(|hub| hub.snapshot_latest_turn_steps(session_id))
            })
            .map(|(turn_id, steps, duration_ms)| DirectMessageMeta {
                runtime: normalize_blank_text(Some(sender.activity_source.clone())),
                turn_id: Some(turn_id),
                duration_ms,
                steps,
                ..Default::default()
            })
    } else {
        None
    };
    let mut message = Message {
        id: msg_id,
        publication_id: Some(body.publication_id),
        seq: 0,
        sender_id: sender.id,
        sender_name: sender.name,
        sender_channel_id: msg_sender_channel_id,
        sender_channel_name: msg_sender_channel_name,
        content,
        capabilities,
        mentioned_member_ids,
        mentioned_group_ids,
        group_mentions,
        recipient_ids,
        reply_to_message_id,
        created_at: now,
        deliveries,
        message_kind: conflua_domain::models::MessageKind::Chat,
        direct_meta,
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

pub(super) async fn publish_as_human(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<PublishMessageBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    publish_internal(state, channel_id, None, body, headers, rid).await
}

pub(super) async fn publish_as_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<PublishMessageBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    publish_internal(state, channel_id, Some(member_id), body, headers, rid).await
}
