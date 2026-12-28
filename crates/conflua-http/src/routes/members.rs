use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    validate_group_parent, AgentRuntime, Member, MemberContextQuery, MemberGroup, MemberKind,
    Presence, Session,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::MessageFilter;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

use crate::error::{deserialize_some, get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateGroupBody {
    name: String,
    parent_group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateGroupBody {
    name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    parent_group_id: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateMemberBody {
    name: String,
    group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateMemberBody {
    name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    group_id: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BindMemberBody {
    session_id: String,
    runtime: Option<String>,
    provider: Option<String>,
    name: Option<String>,
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContextBody {
    message_id: Option<String>,
    message_seq: Option<i64>,
    keyword: Option<String>,
    before_seq: Option<i64>,
    after_seq: Option<i64>,
    #[serde(default = "default_limit_50")]
    limit: i64,
}

fn default_limit_50() -> i64 {
    50
}

#[derive(Debug, Deserialize)]
struct RuntimeQuery {
    #[serde(default = "default_codex")]
    runtime: String,
}

#[derive(Debug, Deserialize)]
struct SessionModelsQuery {
    #[serde(default = "default_codex")]
    runtime: String,
    #[serde(default)]
    all: bool,
}

fn default_codex() -> String {
    "codex".to_string()
}

async fn get_member_tree(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let groups = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "groups": groups,
        "members": members,
    }))
    .into_response())
}

async fn create_group(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateGroupBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let existing = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let by_id: HashMap<String, MemberGroup> =
        existing.into_iter().map(|g| (g.id.clone(), g)).collect();
    validate_group_parent(&by_id, body.parent_group_id.as_deref(), None)
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let group = MemberGroup {
        id: new_tsid(),
        room_id: ch.room_id,
        channel_id: ch.id,
        name: name.to_string(),
        parent_group_id: body.parent_group_id,
        deleted_at: None,
    };
    state
        .storage
        .insert_member_group(&group)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok((StatusCode::CREATED, Json(group)).into_response())
}

async fn update_group(
    State(state): State<AppState>,
    Path((channel_id, group_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateGroupBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let groups = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let by_id: HashMap<String, MemberGroup> =
        groups.into_iter().map(|g| (g.id.clone(), g)).collect();
    let mut group = by_id.get(&group_id).cloned().ok_or_else(|| {
        AppError::new(
            DomainError::not_found("member_group_not_found", "成员分组不存在"),
            rid.clone(),
        )
    })?;
    if let Some(name) = body.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
        group.name = trimmed.to_string();
    }
    if let Some(next_parent) = body.parent_group_id {
        validate_group_parent(&by_id, next_parent.as_deref(), Some(&group.id))
            .map_err(|e| AppError::new(e, rid.clone()))?;
        group.parent_group_id = next_parent;
    }
    state
        .storage
        .update_member_group(&group)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(group).into_response())
}

async fn delete_group(
    State(state): State<AppState>,
    Path((channel_id, group_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    state
        .storage
        .delete_member_group(&ch.room_id, &ch.id, &group_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    // Exact contract: DELETE /api/channel/{ch}/member/group/{gid} returns 204.
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn create_member(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let name = body.name.trim();
    if name.is_empty() || name.contains('\0') {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let initials: String = name.chars().take(2).collect::<String>().to_uppercase();
    let member = Member {
        id: new_tsid(),
        kind: MemberKind::Agent,
        session_id: None,
        group_id: body.group_id,
        name: name.to_string(),
        initials,
        presence: Presence::Unknown,
        activity: "未绑定会话".to_string(),
        activity_source: "member".to_string(),
        observed_at: Some(Utc::now()),
        deleted_at: None,
    };
    state
        .storage
        .insert_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| {
            let mapped = if e.code == "resource_conflict" {
                DomainError::conflict("member_name_conflict", "成员名称已存在")
            } else {
                e
            };
            AppError::new(mapped, rid)
        })?;
    Ok((StatusCode::CREATED, Json(member)).into_response())
}

async fn update_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut member = state
        .storage
        .find_member(&ch.room_id, &ch.id, &member_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("member_not_found", "成员不存在"),
                rid.clone(),
            )
        })?;
    if member.kind == MemberKind::Human {
        return Err(AppError::new(
            DomainError::invalid_input("human_member_edit_forbidden", "不能编辑固定用户成员"),
            rid,
        ));
    }
    if let Some(name) = body.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
        member.name = trimmed.to_string();
        member.initials = trimmed.chars().take(2).collect::<String>().to_uppercase();
    }
    if let Some(group_opt) = body.group_id {
        member.group_id = group_opt;
    }
    state
        .storage
        .update_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(member).into_response())
}

async fn delete_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let member = state
        .storage
        .find_member(&ch.room_id, &ch.id, &member_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("member_not_found", "成员不存在"),
                rid.clone(),
            )
        })?;
    if member.kind == MemberKind::Human {
        return Err(AppError::new(
            DomainError::invalid_input("human_member_delete_forbidden", "不能删除固定用户成员"),
            rid,
        ));
    }
    state
        .storage
        .delete_member(&ch.room_id, &ch.id, &member_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    // Exact contract: DELETE /api/channel/{ch}/member/{id} returns 200.
    Ok((
        StatusCode::OK,
        Json(json!({ "member": member, "deleted": true })),
    )
        .into_response())
}

async fn bind_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<BindMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut member = state
        .storage
        .find_member(&ch.room_id, &ch.id, &member_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("member_not_found", "成员不存在"),
                rid.clone(),
            )
        })?;
    let now = Utc::now();
    if state
        .storage
        .find_session(&ch.room_id, &body.session_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .is_none()
    {
        let rt = body
            .runtime
            .as_deref()
            .and_then(|r| match r.trim().to_ascii_lowercase().as_str() {
                "antigravity" | "agy" => Some(AgentRuntime::Antigravity),
                "grok" => Some(AgentRuntime::Grok),
                "claude" | "claude-code" => Some(AgentRuntime::Claude),
                "codex" => Some(AgentRuntime::Codex),
                _ => None,
            })
            .unwrap_or(AgentRuntime::Codex);
        let provider = body
            .provider
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| rt.as_str().to_string());
        let name = body
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| body.session_id.clone());
        state
            .storage
            .upsert_session(
                &ch.room_id,
                &Session {
                    id: body.session_id.clone(),
                    name,
                    provider,
                    runtime: rt.as_str().to_string(),
                    presence: Presence::Available,
                    model: body.model,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let bound_runtime = state
        .storage
        .find_session(&ch.room_id, &body.session_id)
        .await
        .ok()
        .flatten()
        .map(|s| s.runtime)
        .unwrap_or_else(|| "codex".to_string());
    state
        .runtime_adapter
        .remember_session_runtime(&body.session_id, &bound_runtime);
    member.session_id = Some(body.session_id);
    member.presence = Presence::Available;
    member.observed_at = Some(now);
    state
        .storage
        .update_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(member).into_response())
}

async fn unbind_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut member = state
        .storage
        .find_member(&ch.room_id, &ch.id, &member_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("member_not_found", "成员不存在"),
                rid.clone(),
            )
        })?;
    member.session_id = None;
    member.presence = Presence::Unknown;
    member.observed_at = Some(Utc::now());
    state
        .storage
        .update_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(member).into_response())
}

async fn member_catalog(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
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
    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let target = members.iter().find(|m| m.id == member_id).ok_or_else(|| {
        AppError::new(
            DomainError::not_found("member_not_found", "成员不存在"),
            rid,
        )
    })?;
    Ok(Json(json!({
        "roomId": room.id,
        "roomName": room.name,
        "channelId": ch.id,
        "channelName": ch.name,
        "workingPath": if ch.working_path.is_empty() { room.workspace_path } else { ch.working_path },
        "memberId": target.id,
        "memberName": target.name,
        "members": members,
    }))
    .into_response())
}

async fn member_context(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<ContextBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let messages = if let Some(mid) = &body.message_id {
        state
            .storage
            .find_message(&ch.room_id, &ch.id, mid)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
            .into_iter()
            .collect::<Vec<_>>()
    } else if let Some(seq) = body.message_seq {
        state
            .storage
            .find_message_by_seq(&ch.room_id, &ch.id, seq)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
            .into_iter()
            .collect::<Vec<_>>()
    } else {
        state
            .storage
            .select_message_window(
                &ch.room_id,
                &ch.id,
                &MessageFilter {
                    member_id: Some(member_id.clone()),
                    keyword: body.keyword.clone(),
                    before_seq: body.before_seq,
                    after_seq: body.after_seq,
                    limit: body.limit,
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
    };

    let msg_ids: Vec<String> = messages.iter().map(|m| m.id.clone()).collect();
    let _ = state
        .storage
        .record_context_query(&MemberContextQuery {
            id: new_tsid(),
            room_id: ch.room_id,
            channel_id: ch.id,
            member_id: member_id.clone(),
            message_id: body.message_id,
            keyword: body.keyword,
            before_seq: body.before_seq,
            after_seq: body.after_seq,
            page_limit: body.limit.clamp(1, 200),
            provided_at: Utc::now(),
            message_ids: msg_ids,
        })
        .await;

    Ok(Json(json!({
        "memberId": member_id,
        "messages": messages,
    }))
    .into_response())
}

async fn get_session_member(
    State(state): State<AppState>,
    Path((channel_id, session_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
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
    let found = members
        .into_iter()
        .find(|m| m.session_id.as_deref() == Some(session_id.as_str()))
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("session_not_joined", "当前会话尚未加入此频道"),
                rid,
            )
        })?;
    Ok(Json(found).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateSessionBody {
    runtime: String,
    #[serde(alias = "cwd")]
    working_path: String,
    model: Option<String>,
    reasoning_effort: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateSessionModelBody {
    session_id: Option<String>,
    model: Option<String>,
    reasoning_effort: Option<String>,
}

struct ResolvedMemberSession {
    room_id: String,
    session_id: String,
    cwd: String,
    runtime: String,
    session: Option<Session>,
}

async fn resolve_member_session(
    state: &AppState,
    channel_id: &str,
    member_id: &str,
    rid: &str,
) -> Result<ResolvedMemberSession, AppError> {
    let ch = state
        .storage
        .get_channel(channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.to_string()))?;
    let member = state
        .storage
        .find_member(&ch.room_id, &ch.id, member_id)
        .await
        .map_err(|e| AppError::new(e, rid.to_string()))?
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("member_not_found", "成员不存在"),
                rid.to_string(),
            )
        })?;
    let sid = member.session_id.ok_or_else(|| {
        AppError::new(
            DomainError::invalid_input("member_not_bound", "成员未绑定会话"),
            rid.to_string(),
        )
    })?;
    let mut cwd = ch.working_path;
    if cwd.is_empty() {
        if let Ok(room) = state.storage.get_room(&ch.room_id).await {
            cwd = room.workspace_path;
        }
    }
    let session = state
        .storage
        .find_session(&ch.room_id, &sid)
        .await
        .map_err(|e| AppError::new(e, rid.to_string()))?;
    let runtime = session
        .as_ref()
        .map(|s| s.runtime.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("codex")
        .to_string();
    state
        .runtime_adapter
        .remember_session_runtime(&sid, &runtime);
    Ok(ResolvedMemberSession {
        room_id: ch.room_id,
        session_id: sid,
        cwd,
        runtime,
        session,
    })
}

async fn remember_runtime_from_storage(state: &AppState, session_id: &str) {
    if let Ok(rooms) = state.storage.list_rooms().await {
        for room in rooms {
            if let Ok(Some(sess)) = state.storage.find_session(&room.id, session_id).await {
                let rt = sess.runtime.trim();
                if !rt.is_empty() {
                    state
                        .runtime_adapter
                        .remember_session_runtime(session_id, rt);
                    return;
                }
            }
        }
    }
}

async fn sync_session_model_in_storage(
    state: &AppState,
    resolved: &ResolvedMemberSession,
    catalog: &serde_json::Value,
) {
    let Some(current_model) = catalog
        .get("currentModel")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    let Some(mut sess) = resolved.session.clone() else {
        return;
    };
    if sess.model.as_deref() == Some(current_model) {
        return;
    }
    sess.model = Some(current_model.to_string());
    sess.observed_at = Some(Utc::now());
    let _ = state.storage.upsert_session(&resolved.room_id, &sess).await;
}

async fn member_interrupt(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
    let res = state
        .runtime_adapter
        .interrupt_session(&resolved.session_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(res).into_response())
}

async fn member_resume(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
    let res = state
        .runtime_adapter
        .resume_session(&resolved.session_id, &resolved.cwd)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(res).into_response())
}

async fn member_close_session(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
    let res = state
        .runtime_adapter
        .close_session(&resolved.session_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(res).into_response())
}

async fn member_get_models(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
    let res = state
        .runtime_adapter
        .member_model_catalog(
            &resolved.runtime,
            &resolved.session_id,
            &resolved.cwd,
            resolved.session.as_ref().and_then(|s| s.model.as_deref()),
            resolved.session.as_ref().map(|s| s.provider.as_str()),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    sync_session_model_in_storage(&state, &resolved, &res).await;
    Ok(Json(res).into_response())
}

async fn member_patch_model(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateSessionModelBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
    if let Some(expected) = body
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !expected.eq_ignore_ascii_case(&resolved.session_id) {
            return Err(AppError::new(
                DomainError::conflict("session_binding_changed", "成员会话已变化，请重新选择"),
                rid,
            ));
        }
    }
    let res = state
        .runtime_adapter
        .update_member_model(
            &resolved.runtime,
            &resolved.session_id,
            &resolved.cwd,
            body.model.as_deref(),
            body.reasoning_effort.as_deref(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    sync_session_model_in_storage(&state, &resolved, &res).await;
    Ok(Json(res).into_response())
}

async fn member_list_mcp(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
    let res = state
        .runtime_adapter
        .list_member_mcp_for_runtime(&resolved.runtime, &resolved.session_id, &resolved.cwd)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(res).into_response())
}

async fn create_session(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateSessionBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let created = state
        .runtime_adapter
        .create_session(
            &body.runtime,
            &body.working_path,
            body.model.as_deref(),
            body.reasoning_effort.as_deref(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

async fn patch_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateSessionModelBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    remember_runtime_from_storage(&state, &session_id).await;
    let updated = state
        .runtime_adapter
        .update_session_model(
            &session_id,
            body.model.as_deref(),
            body.reasoning_effort.as_deref(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(updated).into_response())
}

async fn list_session_candidates(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Query(query): Query<RuntimeQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut cwd = ch.working_path.clone();
    if cwd.is_empty() {
        if let Ok(room) = state.storage.get_room(&ch.room_id).await {
            cwd = room.workspace_path;
        }
    }
    let raw_sessions = state
        .runtime_adapter
        .list_sessions(&query.runtime, &cwd)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let room_channels = state
        .storage
        .list_channels(&ch.room_id, Some("active"))
        .await
        .unwrap_or_default();
    let mut channel_members: Vec<(String, String, Vec<Member>)> = Vec::new();
    for c in room_channels {
        let members = state
            .storage
            .list_members(&ch.room_id, &c.id, false)
            .await
            .unwrap_or_default();
        channel_members.push((c.id, c.name, members));
    }

    let items = raw_sessions.as_array().cloned().unwrap_or_default();
    let mut candidates = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned)
        else {
            continue;
        };
        let runtime = item
            .get("runtime")
            .and_then(|v| v.as_str())
            .unwrap_or(&query.runtime)
            .to_string();
        let provider = item
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or(&runtime)
            .to_string();
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(&id)
            .to_string();
        let status = item
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("idle")
            .to_string();
        let archived = item
            .get("archived")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let model = item
            .get("model")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let reasoning_effort = item
            .get("reasoningEffort")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let updated_at = item
            .get("updatedAt")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let item_cwd = item.get("cwd").cloned().unwrap_or(serde_json::Value::Null);

        let usable = !archived && matches!(status.as_str(), "idle" | "active" | "offline");
        let presence = if !usable {
            "unknown"
        } else if status == "offline" {
            "offline"
        } else if status == "active" {
            "busy"
        } else {
            "available"
        };
        let (unavailable_reason, unavailable_reason_code): (Option<&str>, Option<&str>) =
            if archived {
                (
                    Some("会话已归档；请在原会话客户端恢复后刷新"),
                    Some("session_archived"),
                )
            } else if status == "error" {
                (
                    Some("会话状态异常；请检查原会话后刷新"),
                    Some("session_error"),
                )
            } else if !usable {
                (
                    Some(if runtime == "codex" {
                        "未接入当前消息通道，可能未运行或在独立实例中运行；请使用共享 daemon 打开此会话后刷新"
                    } else {
                        "托管会话当前不可用，请检查 CLI 配置后刷新"
                    }),
                    Some("session_not_connected"),
                )
            } else {
                (None, None)
            };

        let mut member_id: Option<String> = None;
        let mut joined_channels = Vec::new();
        for (cid, cname, members) in &channel_members {
            if let Some(m) = members.iter().find(|m| {
                m.deleted_at.is_none()
                    && m.session_id
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&id))
            }) {
                if cid == &ch.id && member_id.is_none() {
                    member_id = Some(m.id.clone());
                }
                joined_channels.push(json!({
                    "channelId": cid,
                    "channelName": cname,
                }));
            }
        }

        candidates.push(json!({
            "id": id,
            "name": name,
            "provider": provider,
            "runtime": runtime,
            "status": status,
            "archived": archived,
            "model": model,
            "reasoningEffort": reasoning_effort,
            "cwd": item_cwd,
            "presence": presence,
            "observedAt": updated_at,
            "canRename": runtime == "codex",
            "memberId": member_id,
            "joinedChannels": joined_channels,
            "usable": usable,
            "unavailableReason": unavailable_reason,
            "unavailableReasonCode": unavailable_reason_code,
        }));
    }
    Ok(Json(candidates).into_response())
}

async fn get_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if let Ok(rooms) = state.storage.list_rooms().await {
        for room in rooms {
            if let Ok(Some(sess)) = state.storage.find_session(&room.id, &session_id).await {
                let status = match sess.presence {
                    Presence::Busy => "active",
                    Presence::Available => "idle",
                    Presence::Offline => "offline",
                    Presence::Unknown => "unavailable",
                };
                return Ok(Json(json!({
                    "id": sess.id,
                    "provider": sess.provider,
                    "runtime": sess.runtime,
                    "name": sess.name,
                    "status": status,
                    "archived": false,
                    "model": sess.model,
                    "reasoningEffort": serde_json::Value::Null,
                    "cwd": room.workspace_path,
                    "usable": status != "unavailable",
                    "canRename": sess.can_rename,
                }))
                .into_response());
            }
        }
    }
    Err(AppError::new(
        DomainError::not_found("session_not_found", "会话不存在"),
        rid,
    ))
}

async fn session_models(
    State(state): State<AppState>,
    Query(query): Query<SessionModelsQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let models = state
        .runtime_adapter
        .list_session_models(&query.runtime, query.all)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(models).into_response())
}

async fn session_close(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    remember_runtime_from_storage(&state, &session_id).await;
    let result = state
        .runtime_adapter
        .close_session(&session_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(result).into_response())
}

async fn session_bindings(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Response {
    let mut bindings = Vec::new();
    if let Ok(rooms) = state.storage.list_rooms().await {
        for room in rooms {
            if let Ok(channels) = state.storage.list_channels(&room.id, None).await {
                for ch in channels {
                    if let Ok(members) = state.storage.list_members(&room.id, &ch.id, false).await {
                        for m in members {
                            if m.deleted_at.is_none()
                                && m.session_id
                                    .as_deref()
                                    .is_some_and(|s| s.eq_ignore_ascii_case(&session_id))
                            {
                                bindings.push(json!({
                                    "roomId": room.id,
                                    "channelId": ch.id,
                                    "memberId": m.id,
                                    "memberName": m.name,
                                }));
                            }
                        }
                    }
                }
            }
        }
    }
    Json(bindings).into_response()
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/channel/{channel_id}/member/tree", get(get_member_tree))
        .route("/channel/{channel_id}/member/group", post(create_group))
        .route(
            "/channel/{channel_id}/member/group/{group_id}",
            patch(update_group).delete(delete_group),
        )
        .route("/channel/{channel_id}/member", post(create_member))
        .route("/channel/{channel_id}/member/add", post(create_member))
        .route(
            "/channel/{channel_id}/member/{member_id}",
            patch(update_member).delete(delete_member),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/bind",
            post(bind_member),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/unbind",
            post(unbind_member),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/remove",
            post(|s, Path((ch, mid)): Path<(String, String)>, e| {
                delete_member(s, Path((ch, mid)), e)
            }),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/interrupt",
            post(member_interrupt),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/resume",
            post(member_resume),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/close-session",
            post(member_close_session),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/model",
            get(member_get_models).patch(member_patch_model),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/mcp",
            get(member_list_mcp),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/catalog",
            get(member_catalog),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/context",
            post(member_context),
        )
        .route(
            "/channel/{channel_id}/session",
            get(list_session_candidates),
        )
        .route(
            "/channel/{channel_id}/session/{session_id}/member",
            get(get_session_member),
        )
        .route("/session", post(create_session))
        .route("/session/models", get(session_models))
        .route(
            "/session/{session_id}",
            get(get_session).patch(patch_session),
        )
        .route("/session/{session_id}/close", post(session_close))
        .route("/session/{session_id}/bindings", get(session_bindings))
}
