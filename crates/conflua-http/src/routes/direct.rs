use std::collections::HashSet;
use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::markdown::inline_skills;
use conflua_domain::models::{
    validate_and_normalize_capabilities, validate_reference_id, CapabilityReference, Channel,
    DirectChannelState, DirectMessageMeta, HostingMode, Member, MemberKind, Message, MessageKind,
    Presence, Room,
};
use conflua_domain::preferences::{
    resolve_effective_default_model, resolve_effective_reasoning_effort,
};
use conflua_domain::tsid::new_tsid;
use conflua_runtimes::terminal::direct_bridge::DirectStreamBridge;
use conflua_runtimes::traits::{CapabilityRef, DeliveryRequest, PromptMode, RuntimeKind};
use conflua_storage::{
    validate_publication_replay, DirectAgentSwitchRequest, PublicationRecord, PublishOutcome,
};
use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::broadcast::error::RecvError;

use crate::direct_stream::DirectTurnPersistContext;
use crate::error::{get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::runtime_adapter::project_delivery_content_and_images;
use crate::state::AppState;

const DIRECT_DEFAULT_HUMAN_NAME: &str = "用户";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectContextRef {
    #[serde(alias = "room_id")]
    pub room_id: String,
    #[serde(alias = "room_name")]
    pub room_name: String,
    #[serde(alias = "channel_id")]
    pub channel_id: String,
    #[serde(alias = "channel_name")]
    pub channel_name: String,
}

impl DirectContextRef {
    fn validate(&self) -> Result<(), DomainError> {
        for val in [
            self.room_id.as_str(),
            self.room_name.as_str(),
            self.channel_id.as_str(),
            self.channel_name.as_str(),
        ] {
            if val.contains('\0') || val.trim().is_empty() || val.chars().count() > 256 {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "contextRef 字段无效",
                ));
            }
        }
        Ok(())
    }

    pub fn format_header(&self) -> String {
        format!(
            "[只读参考上下文：用户当前正在查看项目「{}」（roomId: {}）的频道「{}」（channelId: {}）。仅作参考以便按需调用 Conflua MCP，请勿切换当前工作目录。]",
            self.room_name.trim(),
            self.room_id.trim(),
            self.channel_name.trim(),
            self.channel_id.trim(),
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectMessageBody {
    #[serde(default, alias = "publication_id")]
    pub publication_id: Option<String>,
    pub content: String,
    pub runtime: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default, alias = "reasoning_effort")]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<CapabilityReference>,
    #[serde(default, alias = "reply_to_message_id")]
    pub reply_to_message_id: Option<String>,
    #[serde(default, alias = "context_ref")]
    pub context_ref: Option<DirectContextRef>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectSelectionBody {
    pub runtime: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default, alias = "reasoning_effort")]
    pub reasoning_effort: Option<String>,
}

fn parse_direct_runtime(raw: &str) -> Result<RuntimeKind, DomainError> {
    RuntimeKind::parse(raw).ok_or_else(|| {
        DomainError::invalid_input(
            "validation_error",
            format!("不支持的运行时: {}", raw.trim()),
        )
    })
}

fn normalize_opt_field(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn validate_no_nul(raw: Option<&str>) -> Result<(), DomainError> {
    if raw.is_some_and(|s| s.contains('\0')) {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    Ok(())
}

async fn load_direct_room_and_channel(
    state: &AppState,
    channel_id: &str,
) -> Result<(Room, Channel), DomainError> {
    let ch = state.storage.get_channel(channel_id).await?;
    let room = state.storage.get_room(&ch.room_id).await?;
    if !room.is_direct() {
        return Err(DomainError::conflict(
            "direct_room_required",
            "仅内置默认直聊项目支持直聊接口",
        ));
    }
    Ok((room, ch))
}

async fn build_direct_state_json(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<Value, DomainError> {
    let stored = state
        .storage
        .get_direct_channel_state(room_id, channel_id)
        .await?;
    let presence = match stored.as_ref().and_then(|s| s.session_id.as_deref()) {
        Some(sid) => state
            .storage
            .find_session(room_id, sid)
            .await
            .ok()
            .flatten()
            .map(|s| Value::String(s.presence.as_str().to_string()))
            .unwrap_or(Value::Null),
        None => Value::Null,
    };
    let active_turn = state.direct_streams.active_snapshot(channel_id);
    Ok(json!({
        "roomId": room_id,
        "channelId": channel_id,
        "runtime": stored.as_ref().map(|s| s.runtime.as_str()),
        "model": stored.as_ref().and_then(|s| s.model.as_deref()),
        "reasoningEffort": stored.as_ref().and_then(|s| s.reasoning_effort.as_deref()),
        "memberId": stored.as_ref().and_then(|s| s.member_id.as_deref()),
        "sessionId": stored.as_ref().and_then(|s| s.session_id.as_deref()),
        "presence": presence,
        "activeTurn": active_turn,
    }))
}

async fn resolve_model_and_effort(
    state: &AppState,
    runtime: RuntimeKind,
    explicit_model: Option<String>,
    explicit_effort: Option<String>,
) -> (Option<String>, Option<String>) {
    let prefs = state.preferences.load().ok();
    let agent_prefs = prefs
        .as_ref()
        .and_then(|p| conflua_domain::preferences::agent_prefs_for(p, runtime.as_str()));

    let mut model = normalize_opt_field(explicit_model);
    let mut effort = normalize_opt_field(explicit_effort);

    if model.is_none() || effort.is_none() {
        let catalog = state
            .runtime_adapter
            .list_session_models(runtime.as_str(), false)
            .await
            .ok();
        let options: Vec<Value> = catalog
            .as_ref()
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        if model.is_none() {
            let selectable_ids: Vec<String> = options
                .iter()
                .filter_map(|item| {
                    item.get("model")
                        .or_else(|| item.get("id"))
                        .or_else(|| item.get("modelId"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                })
                .collect();
            model = resolve_effective_default_model(
                &selectable_ids,
                agent_prefs.and_then(|a| a.default_model.as_deref()),
            )
            .map(ToOwned::to_owned)
            .or_else(|| {
                agent_prefs
                    .and_then(|a| a.default_model.clone())
                    .filter(|s| !s.trim().is_empty())
            });
        }

        if effort.is_none() {
            if let Some(ref model_id) = model {
                let configured = agent_prefs
                    .and_then(|a| a.model_reasoning_efforts.as_ref())
                    .and_then(|map| map.get(model_id))
                    .map(String::as_str);
                let opt = options.iter().find(|item| {
                    item.get("model")
                        .or_else(|| item.get("id"))
                        .or_else(|| item.get("modelId"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        == Some(model_id.as_str())
                });
                if let Some(opt) = opt {
                    let supported: Vec<String> = opt
                        .get("supportedReasoningEfforts")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(ToOwned::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    let upstream_default =
                        opt.get("defaultReasoningEffort").and_then(Value::as_str);
                    if !supported.is_empty() {
                        effort = resolve_effective_reasoning_effort(
                            &supported,
                            upstream_default,
                            configured,
                        );
                    }
                } else {
                    effort = configured.map(ToOwned::to_owned);
                }
            }
        }
    }

    (model, effort)
}

async fn ensure_channel_human_member(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<Member, DomainError> {
    let members = state
        .storage
        .list_members(room_id, channel_id, false)
        .await?;
    if let Some(existing) = members.into_iter().find(|m| m.kind == MemberKind::Human) {
        return Ok(existing);
    }
    let human = Member {
        id: new_tsid(),
        kind: MemberKind::Human,
        session_id: None,
        group_id: None,
        name: DIRECT_DEFAULT_HUMAN_NAME.to_string(),
        initials: DIRECT_DEFAULT_HUMAN_NAME.to_string(),
        presence: Presence::Available,
        activity: String::new(),
        activity_source: "user".to_string(),
        observed_at: None,
        deleted_at: None,
        hosting_mode: HostingMode::Managed,
        last_external_seen_at: None,
    };
    state
        .storage
        .insert_member(room_id, channel_id, &human)
        .await?;
    Ok(human)
}

fn extract_created_session_info(
    val: &Value,
) -> Result<(String, Option<String>, Option<String>), DomainError> {
    let sid = val
        .get("id")
        .or_else(|| val.get("sessionId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DomainError::internal("session_create_invalid", "运行时未返回有效会话 ID"))?
        .to_string();
    let model = val
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let effort = val
        .get("reasoningEffort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    Ok((sid, model, effort))
}

fn format_switch_notice(runtime: RuntimeKind, model: Option<&str>) -> String {
    match model.filter(|s| !s.trim().is_empty()) {
        Some(m) => format!("已切换至 {}（{}）· 新上下文", runtime.display_name(), m),
        None => format!("已切换至 {} · 新上下文", runtime.display_name()),
    }
}

pub(super) async fn get_direct_state(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let (room, ch) = load_direct_room_and_channel(&state, &channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let payload = build_direct_state_json(&state, &room.id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(payload).into_response())
}

pub(super) async fn direct_stream_sse(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, AppError> {
    let rid = get_req_id(ext.as_ref());
    let (_room, ch) = load_direct_room_and_channel(&state, &channel_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let ch_id = ch.id;
    // Subscribe BEFORE reading the active snapshot so zero events are missed across reconnects.
    let rx = state.direct_streams.subscribe();
    let initial = Event::default().event("direct_state").data(
        json!({
            "channelId": ch_id,
            "activeTurn": state.direct_streams.active_snapshot(&ch_id),
        })
        .to_string(),
    );

    let live_stream = stream::unfold((rx, ch_id), |(mut rx, ch_id)| async move {
        loop {
            match rx.recv().await {
                Ok(ev) if ev.channel_id == ch_id => {
                    let event = Event::default()
                        .event(ev.event_type)
                        .data(ev.payload.to_string());
                    return Some((Ok(event), (rx, ch_id)));
                }
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return None,
            }
        }
    });

    let combined = stream::once(async move { Ok(initial) }).chain(live_stream);
    Ok(Sse::new(combined).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    ))
}

pub(super) async fn update_direct_selection(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<DirectSelectionBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    validate_no_nul(Some(&body.runtime)).map_err(|e| AppError::new(e, rid.clone()))?;
    validate_no_nul(body.model.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    validate_no_nul(body.reasoning_effort.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    let runtime = parse_direct_runtime(&body.runtime).map_err(|e| AppError::new(e, rid.clone()))?;

    let (room, ch) = load_direct_room_and_channel(&state, &channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let lock = state.direct_streams.channel_lock(&ch.id);
    let _guard = lock.lock().await;

    if state.direct_streams.is_turn_active(&ch.id) {
        return Err(AppError::new(
            DomainError::conflict(
                "direct_turn_in_progress",
                "当前直聊轮次正在生成中，请等待完成或先中断生成",
            ),
            rid,
        ));
    }

    let (model, effort) =
        resolve_model_and_effort(&state, runtime, body.model, body.reasoning_effort).await;
    let prev = state
        .storage
        .get_direct_channel_state(&room.id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let now = Utc::now();
    let mut notice_message: Option<Message> = None;
    let mut old_session_to_close: Option<String> = None;

    let (member_id, session_id) = match prev {
        Some(ref p)
            if p.runtime == runtime.as_str()
                && p.session_id
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()) =>
        {
            let sid = p.session_id.clone().unwrap();
            if p.model != model || p.reasoning_effort != effort {
                state
                    .runtime_adapter
                    .remember_session_runtime(&sid, runtime.as_str());
                state
                    .runtime_adapter
                    .remember_session_prompt_mode(&sid, PromptMode::Direct);
                match state
                    .runtime_adapter
                    .update_member_model(
                        runtime.as_str(),
                        &sid,
                        &room.workspace_path,
                        model.as_deref(),
                        effort.as_deref(),
                    )
                    .await
                {
                    Ok(_) => (p.member_id.clone(), p.session_id.clone()),
                    Err(err) if err.kind == DomainErrorKind::InvalidInput => {
                        return Err(AppError::new(err, rid));
                    }
                    Err(err) => {
                        tracing::warn!(
                            channel_id = %ch.id,
                            runtime = %runtime.as_str(),
                            session_id = %sid,
                            error_code = %err.code,
                            error = %err,
                            "direct session model update failed; clearing stale session binding"
                        );
                        old_session_to_close = Some(sid);
                        (None, None)
                    }
                }
            } else {
                (p.member_id.clone(), p.session_id.clone())
            }
        }
        Some(ref p)
            if p.session_id
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()) =>
        {
            // Switching away from an existing bound runtime session:
            // close the old session (best-effort, non-blocking), write exactly one `system_notice`,
            // and clear `(member_id, session_id)` so the next `POST /direct/message` lazily creates
            // the new session without emitting a duplicate notice.
            old_session_to_close = p.session_id.clone();
            let sender_id = match p.member_id.clone() {
                Some(mid) => mid,
                None => {
                    ensure_channel_human_member(&state, &room.id, &ch.id)
                        .await
                        .map_err(|e| AppError::new(e, rid.clone()))?
                        .id
                }
            };
            let mut notice = Message {
                id: new_tsid(),
                publication_id: None,
                seq: 0,
                sender_id,
                sender_name: runtime.display_name().to_string(),
                sender_channel_id: None,
                sender_channel_name: None,
                content: format_switch_notice(runtime, model.as_deref()),
                capabilities: Vec::new(),
                mentioned_member_ids: Vec::new(),
                mentioned_group_ids: Vec::new(),
                group_mentions: Vec::new(),
                recipient_ids: Vec::new(),
                reply_to_message_id: None,
                created_at: now,
                deliveries: Vec::new(),
                message_kind: MessageKind::SystemNotice,
                direct_meta: Some(DirectMessageMeta {
                    runtime: Some(runtime.as_str().to_string()),
                    model: model.clone(),
                    reasoning_effort: effort.clone(),
                    turn_id: None,
                    turn_status: None,
                    notice_kind: Some("agent_switched".to_string()),
                    previous_runtime: Some(p.runtime.clone()),
                    previous_model: p.model.clone(),
                    ..Default::default()
                }),
            };
            if let PublishOutcome::Created(saved) = state
                .storage
                .publish_direct_message_atomic(&room.id, &ch.id, &mut notice)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?
            {
                notice_message = Some(saved);
            }
            (None, None)
        }
        _ => (None, None),
    };

    let next_state = DirectChannelState {
        room_id: room.id.clone(),
        channel_id: ch.id.clone(),
        runtime: runtime.as_str().to_string(),
        model,
        reasoning_effort: effort,
        member_id,
        session_id,
        updated_at: now,
    };
    state
        .storage
        .upsert_direct_channel_state(&next_state)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    if let Some(old_sid) = old_session_to_close {
        let rt_adapter = state.runtime_adapter.clone();
        tokio::spawn(async move {
            let _ = rt_adapter.close_session_on_removal(&old_sid).await;
        });
    }

    let mut payload = build_direct_state_json(&state, &room.id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    if let Some(notice) = notice_message {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert(
                "noticeMessage".to_string(),
                serde_json::to_value(notice).unwrap_or(Value::Null),
            );
        }
    }
    Ok(Json(payload).into_response())
}

pub(super) async fn send_direct_message(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<DirectMessageBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    validate_no_nul(Some(&body.content)).map_err(|e| AppError::new(e, rid.clone()))?;
    validate_no_nul(Some(&body.runtime)).map_err(|e| AppError::new(e, rid.clone()))?;
    validate_no_nul(body.model.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    validate_no_nul(body.reasoning_effort.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    validate_no_nul(body.publication_id.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    validate_no_nul(body.reply_to_message_id.as_deref())
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(ref ctx_ref) = body.context_ref {
        ctx_ref
            .validate()
            .map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let content = body.content.trim().to_string();
    if content.is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "消息内容不能为空"),
            rid,
        ));
    }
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
    let runtime = parse_direct_runtime(&body.runtime).map_err(|e| AppError::new(e, rid.clone()))?;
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
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let explicit_pub_id = normalize_opt_field(body.publication_id);
    if let Some(ref pub_id) = explicit_pub_id {
        validate_reference_id(pub_id).map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let reply_to_message_id = normalize_opt_field(body.reply_to_message_id);

    let (room, ch) = load_direct_room_and_channel(&state, &channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let working_path = if ch.working_path.trim().is_empty() {
        room.workspace_path.clone()
    } else {
        ch.working_path.clone()
    };

    let lock = state.direct_streams.channel_lock(&ch.id);
    let _guard = lock.lock().await;

    let human = ensure_channel_human_member(&state, &room.id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    // Check `publication_id` replay/cleared state BEFORE any runtime session creation,
    // agent switch, or `system_notice` side effect.
    if let Some(ref pub_id) = explicit_pub_id {
        match state
            .storage
            .find_publication_state(&room.id, &ch.id, &human.id, pub_id)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
        {
            Some(PublicationRecord::Cleared) => {
                return Err(AppError::new(
                    DomainError::conflict(
                        "publication_cleared",
                        "该发布记录已清空，请使用新的发布标识",
                    ),
                    rid,
                ));
            }
            Some(PublicationRecord::Active(existing)) => {
                validate_publication_replay(
                    &existing,
                    &content,
                    &[],
                    &[],
                    reply_to_message_id.as_deref(),
                    &capabilities,
                )
                .map_err(|e| AppError::new(e, rid.clone()))?;
                let state_json = build_direct_state_json(&state, &room.id, &ch.id)
                    .await
                    .map_err(|e| AppError::new(e, rid))?;
                return Ok((
                    StatusCode::OK,
                    Json(json!({
                        "message": existing,
                        "noticeMessage": Value::Null,
                        "state": state_json,
                        "activeTurn": state.direct_streams.active_snapshot(&ch.id),
                    })),
                )
                    .into_response());
            }
            None => {}
        }
    }

    if state.direct_streams.is_turn_active(&ch.id) {
        return Err(AppError::new(
            DomainError::conflict(
                "direct_turn_in_progress",
                "当前直聊轮次正在生成中，请等待完成或先中断生成",
            ),
            rid,
        ));
    }

    let (resolved_model, resolved_effort) =
        resolve_model_and_effort(&state, runtime, body.model, body.reasoning_effort).await;
    let prev_state = state
        .storage
        .get_direct_channel_state(&room.id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let now = Utc::now();
    let mut old_session_to_close: Option<String> = None;
    let mut notice_content: Option<String> = None;
    let mut notice_meta: Option<DirectMessageMeta> = None;

    let (session_id, effective_model, effective_effort, is_new_session) = match prev_state.as_ref()
    {
        Some(prev)
            if prev.runtime == runtime.as_str()
                && prev
                    .session_id
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()) =>
        {
            let sid = prev.session_id.clone().unwrap();
            state
                .runtime_adapter
                .remember_session_runtime(&sid, runtime.as_str());
            state
                .runtime_adapter
                .remember_session_prompt_mode(&sid, PromptMode::Direct);

            let connected = state
                .runtime_adapter
                .connected_sessions(std::slice::from_ref(&sid))
                .await
                .unwrap_or_default()
                .contains(&sid);
            let mut active_sid = sid.clone();
            let mut eff_model = resolved_model.clone().or_else(|| prev.model.clone());
            let mut eff_effort = resolved_effort
                .clone()
                .or_else(|| prev.reasoning_effort.clone());
            let mut recreated = false;

            if !connected {
                match state
                    .runtime_adapter
                    .resume_direct_session(&sid, &working_path, eff_effort.as_deref())
                    .await
                {
                    Ok(_) => {}
                    Err(resume_err) => {
                        tracing::warn!(
                            channel_id = %ch.id,
                            session_id = %sid,
                            error = %resume_err,
                            "direct session resume failed; creating replacement session"
                        );
                        let created = state
                            .runtime_adapter
                            .create_direct_session(
                                runtime.as_str(),
                                &working_path,
                                eff_model.as_deref(),
                                eff_effort.as_deref(),
                            )
                            .await
                            .map_err(|e| AppError::new(e, rid.clone()))?;
                        let (new_sid, cm, ce) = extract_created_session_info(&created)
                            .map_err(|e| AppError::new(e, rid.clone()))?;
                        active_sid = new_sid;
                        eff_model = cm.or(eff_model);
                        eff_effort = ce.or(eff_effort);
                        recreated = true;
                    }
                }
            }

            if !recreated && (prev.model != eff_model || prev.reasoning_effort != eff_effort) {
                if let Err(err) = state
                    .runtime_adapter
                    .update_member_model(
                        runtime.as_str(),
                        &active_sid,
                        &working_path,
                        eff_model.as_deref(),
                        eff_effort.as_deref(),
                    )
                    .await
                {
                    if err.kind == DomainErrorKind::InvalidInput {
                        return Err(AppError::new(err, rid));
                    }
                    tracing::warn!(
                        channel_id = %ch.id,
                        runtime = %runtime.as_str(),
                        session_id = %active_sid,
                        error_code = %err.code,
                        error = %err,
                        "direct session model update failed; creating replacement session"
                    );
                    old_session_to_close = Some(active_sid.clone());
                    let created = state
                        .runtime_adapter
                        .create_direct_session(
                            runtime.as_str(),
                            &working_path,
                            eff_model.as_deref(),
                            eff_effort.as_deref(),
                        )
                        .await
                        .map_err(|e| AppError::new(e, rid.clone()))?;
                    let (new_sid, cm, ce) = extract_created_session_info(&created)
                        .map_err(|e| AppError::new(e, rid.clone()))?;
                    active_sid = new_sid;
                    eff_model = cm.or(eff_model);
                    eff_effort = ce.or(eff_effort);
                    recreated = true;
                }
            }

            (active_sid, eff_model, eff_effort, recreated)
        }
        Some(prev)
            if prev
                .session_id
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()) =>
        {
            // Switching directly from an active bound session of another runtime.
            old_session_to_close = prev.session_id.clone();
            notice_content = Some(format_switch_notice(runtime, resolved_model.as_deref()));
            notice_meta = Some(DirectMessageMeta {
                runtime: Some(runtime.as_str().to_string()),
                model: resolved_model.clone(),
                reasoning_effort: resolved_effort.clone(),
                turn_id: None,
                turn_status: None,
                notice_kind: Some("agent_switched".to_string()),
                previous_runtime: Some(prev.runtime.clone()),
                previous_model: prev.model.clone(),
                ..Default::default()
            });
            let created = state
                .runtime_adapter
                .create_direct_session(
                    runtime.as_str(),
                    &working_path,
                    resolved_model.as_deref(),
                    resolved_effort.as_deref(),
                )
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            let (new_sid, cm, ce) = extract_created_session_info(&created)
                .map_err(|e| AppError::new(e, rid.clone()))?;
            (new_sid, cm.or(resolved_model), ce.or(resolved_effort), true)
        }
        Some(_) | None => {
            // Empty channel, preset-only selection, or post-`PATCH /direct/selection`
            // cross-agent switch (where the notice was already recorded and old session closed).
            let created = state
                .runtime_adapter
                .create_direct_session(
                    runtime.as_str(),
                    &working_path,
                    resolved_model.as_deref(),
                    resolved_effort.as_deref(),
                )
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            let (new_sid, cm, ce) = extract_created_session_info(&created)
                .map_err(|e| AppError::new(e, rid.clone()))?;
            (new_sid, cm.or(resolved_model), ce.or(resolved_effort), true)
        }
    };

    state
        .runtime_adapter
        .remember_session_runtime(&session_id, runtime.as_str());
    state
        .runtime_adapter
        .remember_session_prompt_mode(&session_id, PromptMode::Direct);

    let switch_out = state
        .storage
        .switch_direct_channel_agent_atomic(&DirectAgentSwitchRequest {
            room_id: room.id.clone(),
            channel_id: ch.id.clone(),
            runtime: runtime.as_str().to_string(),
            model: effective_model.clone(),
            reasoning_effort: effective_effort.clone(),
            session_id: Some(session_id.clone()),
            session_name: Some(runtime.display_name().to_string()),
            member_name: runtime.display_name().to_string(),
            notice_content,
            notice_meta,
            now,
        })
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let agent_member = switch_out.member.ok_or_else(|| {
        AppError::new(
            DomainError::internal("direct_member_missing", "直聊隐式成员初始化失败"),
            rid.clone(),
        )
    })?;

    // Best-effort close of the previous runtime session without ever blocking the switch.
    if is_new_session {
        if let Some(old_sid) = old_session_to_close.filter(|s| s != &session_id) {
            let rt_adapter = state.runtime_adapter.clone();
            tokio::spawn(async move {
                let _ = rt_adapter.close_session_on_removal(&old_sid).await;
            });
        }
    }

    let pub_id = explicit_pub_id.unwrap_or_else(new_tsid);
    let mut user_msg = Message {
        id: new_tsid(),
        publication_id: Some(pub_id.clone()),
        seq: 0,
        sender_id: human.id.clone(),
        sender_name: human.name.clone(),
        sender_channel_id: None,
        sender_channel_name: None,
        content: content.clone(),
        capabilities: capabilities.clone(),
        mentioned_member_ids: Vec::new(),
        mentioned_group_ids: Vec::new(),
        group_mentions: Vec::new(),
        recipient_ids: Vec::new(),
        reply_to_message_id,
        created_at: now,
        deliveries: Vec::new(),
        message_kind: MessageKind::Chat,
        direct_meta: None,
    };

    let saved_user_msg = match state
        .storage
        .publish_direct_message_atomic(&room.id, &ch.id, &mut user_msg)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
    {
        PublishOutcome::Created(m) => m,
        PublishOutcome::Existing(existing) => {
            let state_json = build_direct_state_json(&state, &room.id, &ch.id)
                .await
                .map_err(|e| AppError::new(e, rid))?;
            return Ok((
                StatusCode::OK,
                Json(json!({
                    "message": existing,
                    "noticeMessage": switch_out.notice_message,
                    "state": state_json,
                    "activeTurn": state.direct_streams.active_snapshot(&ch.id),
                })),
            )
                .into_response());
        }
    };

    // Start the native stream bridge BEFORE delivering so early turn events are never missed.
    let active_turn = if let Some(hub) = state.runtime_adapter.terminal_hub() {
        let after_seq = DirectStreamBridge::capture_session_cursor(&hub, &session_id);
        let persist_ctx = DirectTurnPersistContext {
            storage: state.storage.clone(),
            room_id: room.id.clone(),
            channel_id: ch.id.clone(),
            member_id: agent_member.id.clone(),
            member_name: agent_member.name.clone(),
            runtime: runtime.as_str().to_string(),
            model: effective_model.clone(),
            reasoning_effort: effective_effort.clone(),
        };
        Some(
            state
                .direct_streams
                .start_turn(
                    &hub,
                    session_id.clone(),
                    runtime,
                    effective_model.clone(),
                    after_seq,
                    persist_ctx,
                )
                .map_err(|err| {
                    AppError::new(
                        DomainError::unavailable("direct_stream_unavailable", err.to_string()),
                        rid.clone(),
                    )
                })?,
        )
    } else {
        None
    };

    let delivery_caps: Vec<CapabilityRef> = capabilities
        .iter()
        .map(|c| CapabilityRef {
            kind: c.kind().to_string(),
            id: c.id().to_string(),
            name: c.name().to_string(),
        })
        .collect();
    let (projected_content, delivery_images) = project_delivery_content_and_images(
        Some(&state.config.effective_images_root()),
        &room.id,
        &ch.id,
        &content,
        &working_path,
    );
    let request = DeliveryRequest {
        delivery_id: new_tsid(),
        channel_id: ch.id.clone(),
        sender_channel_id: None,
        message_seq: saved_user_msg.seq,
        sender: human.name.clone(),
        recipient: agent_member.name.clone(),
        target_session_id: session_id.clone(),
        client_message_id: format!("direct-{pub_id}"),
        workspace_path: working_path,
        content: projected_content,
        refer_message_seq: None,
        capabilities: delivery_caps,
        images: delivery_images,
        steer_if_active: false,
        preferred_reasoning_effort: effective_effort,
        prompt_mode: PromptMode::Direct,
        direct_context_header: body
            .context_ref
            .as_ref()
            .map(DirectContextRef::format_header),
    };

    if let Err(err) = state.runtime_adapter.deliver_direct(request).await {
        state
            .direct_streams
            .fail_channel(&ch.id, err.message.clone());
        return Err(AppError::new(err, rid));
    }

    let state_json = build_direct_state_json(&state, &room.id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "message": saved_user_msg,
            "noticeMessage": switch_out.notice_message,
            "state": state_json,
            "activeTurn": active_turn,
        })),
    )
        .into_response())
}

pub(super) async fn interrupt_direct_turn(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let (room, ch) = load_direct_room_and_channel(&state, &channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let lock = state.direct_streams.channel_lock(&ch.id);
    let _guard = lock.lock().await;

    let stored = state
        .storage
        .get_direct_channel_state(&room.id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let active_before = state.direct_streams.active_snapshot(&ch.id);
    let session_id = active_before
        .as_ref()
        .map(|s| s.session_id.clone())
        .or_else(|| stored.and_then(|s| s.session_id));

    let mut interrupted = false;
    if let Some(ref sid) = session_id {
        if let Ok(res) = state.runtime_adapter.interrupt_session(sid).await {
            interrupted = res.get("status").and_then(Value::as_str) == Some("interrupted");
        }
    }
    let cancelled = state
        .direct_streams
        .cancel_channel(&ch.id, Some("interrupted by user".to_string()));
    let did_stop = interrupted || cancelled.is_some();
    let turn_id = cancelled
        .as_ref()
        .map(|c| c.turn_id.clone())
        .or_else(|| active_before.map(|a| a.turn_id));

    Ok(Json(json!({
        "status": if did_stop { "interrupted" } else { "not_running" },
        "sessionId": session_id,
        "turnId": turn_id,
    }))
    .into_response())
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/channel/{channel_id}/direct/state", get(get_direct_state))
        .route(
            "/channel/{channel_id}/direct/stream",
            get(direct_stream_sse),
        )
        .route(
            "/channel/{channel_id}/direct/message",
            post(send_direct_message),
        )
        .route(
            "/channel/{channel_id}/direct/selection",
            patch(update_direct_selection),
        )
        .route(
            "/channel/{channel_id}/direct/interrupt",
            post(interrupt_direct_turn),
        )
}
