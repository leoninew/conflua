use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    expand_group_subtrees, CapabilityReference, Delivery, DeliveryStatus, MemberGroup, MemberKind,
    Message, MessageGroupMention,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::{MessageFilter, PublishOutcome};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::error::{get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
struct MessageListQuery {
    member_id: Option<String>,
    keyword: Option<String>,
    before_seq: Option<i64>,
    after_seq: Option<i64>,
    since: Option<DateTime<Utc>>,
    until: Option<DateTime<Utc>>,
    #[serde(default = "default_limit_50")]
    limit: i64,
}

fn default_limit_50() -> i64 {
    50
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
#[serde(rename_all = "camelCase")]
struct MessageUpdatesBody {
    #[serde(default)]
    message_ids: Vec<String>,
    #[allow(dead_code)]
    #[serde(default)]
    retained_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct QueueQuery {
    member_id: Option<String>,
    before_seq: Option<i64>,
    #[serde(default = "default_limit_50")]
    limit: i64,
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
    Query(query): Query<MessageListQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let limit = query.limit.clamp(1, 200);
    // Fetch limit + 1 to accurately compute `hasMore`.
    let mut rows = state
        .storage
        .select_message_window(
            &ch.room_id,
            &ch.id,
            &MessageFilter {
                member_id: query.member_id,
                keyword: query.keyword,
                before_seq: query.before_seq,
                after_seq: query.after_seq,
                since: query.since,
                until: query.until,
                limit: (limit + 1).min(201),
            },
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;

    let (has_more, next_before_seq) = paginate_ascending_window(&mut rows, limit as usize);

    Ok(Json(json!({
        "messages": rows,
        "hasMore": has_more,
        "nextBeforeSeq": if has_more { next_before_seq } else { None },
        "hasNewer": false,
        "nextAfterSeq": Value::Null,
    }))
    .into_response())
}

/// Trim an ascending message window fetched with `limit + 1` while preserving chronological order.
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
    if body.content.trim().is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input("message_empty", "消息内容不能为空"),
            rid,
        ));
    }
    if body.mentioned_member_ids.is_empty() && body.mentioned_group_ids.is_empty() {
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

    // Idempotent publication lookup
    if let Some(pub_id) = body.publication_id.as_deref() {
        if let Some(existing) = state
            .storage
            .find_publication(&ch.room_id, &ch.id, &sender.id, pub_id)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
        {
            return Ok((StatusCode::OK, Json(existing)).into_response());
        }
    }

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

    // Expand group mentions to recipients
    let groups = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let groups_by_id: HashMap<String, MemberGroup> =
        groups.into_iter().map(|g| (g.id.clone(), g)).collect();
    let mut group_mentions = Vec::new();
    for gid in &body.mentioned_group_ids {
        if let Some(g) = groups_by_id.get(gid) {
            group_mentions.push(MessageGroupMention {
                group_id: g.id.clone(),
                name: g.name.clone(),
            });
        }
    }
    let expanded_groups = expand_group_subtrees(&groups_by_id, &body.mentioned_group_ids);

    let mut recipient_set = HashSet::new();
    let mut recipient_ids = Vec::new();
    let is_eligible_recipient = |m: &&conflua_domain::models::Member| {
        m.id != sender.id && (m.kind == MemberKind::Human || m.session_id.is_some())
    };
    for mid in &body.mentioned_member_ids {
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
        content: body.content,
        capabilities: body.capabilities,
        mentioned_member_ids: body.mentioned_member_ids,
        mentioned_group_ids: body.mentioned_group_ids,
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
    let now = Utc::now();
    let _ = state
        .storage
        .cancel_unfinished_deliveries_for_message(&ch.room_id, &ch.id, &message_id, now)
        .await;
    state
        .storage
        .mark_message_deleted(&ch.room_id, &ch.id, &message_id, now)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({ "id": message_id, "deleted": true })).into_response())
}

async fn message_updates(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<MessageUpdatesBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut messages = Vec::new();
    for id in &body.message_ids {
        if let Some(m) = state
            .storage
            .find_message(&ch.room_id, &ch.id, id)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
        {
            messages.push(m);
        }
    }
    Ok(Json(json!({ "messages": messages })).into_response())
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
    let publisher_id = match member_id {
        Some(mid) => mid,
        None => {
            let members = state
                .storage
                .list_members(&ch.room_id, &ch.id, false)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            members
                .into_iter()
                .find(|m| m.kind == MemberKind::Human)
                .map(|m| m.id)
                .ok_or_else(|| {
                    AppError::new(
                        DomainError::not_found("member_not_found", "成员不存在"),
                        rid.clone(),
                    )
                })?
        }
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
    Query(query): Query<QueueQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let rows = state
        .storage
        .select_message_window(
            &ch.room_id,
            &ch.id,
            &MessageFilter {
                member_id: query.member_id,
                before_seq: query.before_seq,
                limit: query.limit.clamp(1, 200),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let active: Vec<Message> = rows
        .into_iter()
        .filter(|m| {
            m.deliveries
                .iter()
                .any(|d| d.deleted_at.is_none() && d.status.is_active())
        })
        .rev()
        .collect();
    let total = active.len();
    Ok(Json(json!({
        "messages": active,
        "totalMessages": total,
        "hasMore": false,
        "nextBeforeSeq": Value::Null,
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
}
