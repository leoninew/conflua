use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    Channel, ChannelStatus, Member, MemberKind, Presence, Room, WorkspaceKind,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::MessageFilter;
use serde::Deserialize;
use serde_json::json;

use crate::error::{get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::routes::normalize_ws_path;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateRoomBody {
    name: String,
    workspace_path: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateRoomBody {
    name: Option<String>,
    workspace_path: Option<String>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeleteCloseQuery {
    #[serde(default = "default_true")]
    #[allow(dead_code)]
    close_session: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct ListChannelsQuery {
    #[serde(default = "default_active")]
    status: String,
    keyword: Option<String>,
    limit: Option<usize>,
    #[serde(default)]
    offset: usize,
}

fn default_active() -> String {
    "active".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateChannelBody {
    channel_id: Option<String>,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    use_worktree: bool,
    #[allow(dead_code)]
    worktree_name: Option<String>,
    base_branch: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UpdateChannelBody {
    name: Option<String>,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UnarchiveBody {
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SnapshotQuery {
    member_id: Option<String>,
    keyword: Option<String>,
    before_seq: Option<i64>,
    #[serde(default = "default_limit_50")]
    limit: i64,
}

fn default_limit_50() -> i64 {
    50
}

#[derive(Debug, Deserialize)]
struct EventsQuery {
    #[serde(default)]
    after_event_id: i64,
    #[serde(default = "default_limit_200")]
    limit: i64,
}

fn default_limit_200() -> i64 {
    200
}

async fn ensure_human_member(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<(), DomainError> {
    let members = state
        .storage
        .list_members(room_id, channel_id, false)
        .await?;
    if members.iter().any(|m| m.kind == MemberKind::Human) {
        return Ok(());
    }
    let prefs = state.preferences.load().unwrap_or_default();
    let user_name = prefs
        .user_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "用户".to_string());
    let initials: String = user_name.chars().take(1).collect();
    let human = Member {
        id: new_tsid(),
        kind: MemberKind::Human,
        session_id: None,
        group_id: None,
        name: user_name,
        initials,
        presence: Presence::Available,
        activity: "online".to_string(),
        activity_source: "user".to_string(),
        observed_at: Some(Utc::now()),
        deleted_at: None,
    };
    state
        .storage
        .insert_member(room_id, channel_id, &human)
        .await
}

async fn list_rooms(State(state): State<AppState>, ext: Option<Extension<RequestId>>) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let rooms = state
        .storage
        .list_rooms()
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(rooms).into_response())
}

async fn create_room(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateRoomBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let name = body.name.trim();
    if name.is_empty() || name.contains('\0') {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let raw_ws = body.workspace_path.trim();
    if raw_ws.is_empty() || raw_ws.contains('\0') {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let ws_norm = normalize_ws_path(raw_ws);
    let now = Utc::now();
    let room = Room {
        id: new_tsid(),
        name: name.to_string(),
        workspace_path: ws_norm.clone(),
        raw_workspace_path: raw_ws.to_string(),
        description: body.description,
        created_at: Some(now),
        archived_at: None,
        repository_key: None,
    };
    state.storage.insert_room(&room).await.map_err(|e| {
        let mapped = if e.code == "resource_conflict" {
            DomainError::conflict("workspace_path_conflict", "工作目录已被其他聊天室使用")
        } else {
            e
        };
        AppError::new(mapped, rid.clone())
    })?;

    // Automatically create default channel & human member (matching Python RoomService).
    let default_ch = Channel {
        id: new_tsid(),
        room_id: room.id.clone(),
        name: "默认".to_string(),
        description: String::new(),
        working_path: ws_norm,
        is_default: true,
        status: ChannelStatus::Active,
        workspace_kind: WorkspaceKind::Existing,
        branch: None,
        base_branch: None,
        base_commit: None,
        created_at: Some(now),
        archived_at: None,
    };
    state
        .storage
        .insert_channel(&default_ch)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ensure_human_member(&state, &room.id, &default_ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;

    Ok((StatusCode::CREATED, Json(room)).into_response())
}

async fn update_room(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateRoomBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let mut room = state
        .storage
        .get_room(&room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(name) = body.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
        room.name = trimmed.to_string();
    }
    if let Some(ws) = body.workspace_path {
        let trimmed = ws.trim();
        if !trimmed.is_empty() {
            room.raw_workspace_path = trimmed.to_string();
            room.workspace_path = normalize_ws_path(trimmed);
        }
    }
    if let Some(desc) = body.description {
        room.description = desc;
    }
    state
        .storage
        .update_room(&room)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(room).into_response())
}

async fn delete_room(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    Query(_query): Query<DeleteCloseQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    state
        .storage
        .delete_room(&room_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn room_worktree_context(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let room = state
        .storage
        .get_room(&room_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let wts = state.workspace.discover_git_worktrees(&room.workspace_path);
    let wt_json: Vec<serde_json::Value> = wts
        .iter()
        .map(|w| json!({ "path": w.path, "branch": w.branch }))
        .collect();
    Ok(Json(json!({
        "roomId": room.id,
        "workspacePath": room.workspace_path,
        "isGitRepo": !wts.is_empty(),
        "isRepositoryRoot": !wts.is_empty(),
        "currentBranch": wts.first().and_then(|w| w.branch.clone()),
        "worktrees": wt_json,
    }))
    .into_response())
}

async fn list_channels(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    Query(query): Query<ListChannelsQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let room = state
        .storage
        .get_room(&room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut channels = state
        .storage
        .list_channels(&room.id, Some(&query.status))
        .await
        .map_err(|e| AppError::new(e, rid))?;
    for ch in &mut channels {
        if ch.working_path.is_empty() {
            ch.working_path = room.workspace_path.clone();
        }
    }
    if let Some(kw) = &query.keyword {
        let lower = kw.to_lowercase();
        channels.retain(|c| c.name.to_lowercase().contains(&lower));
    }
    let total = channels.len();
    let sliced: Vec<Channel> = channels
        .into_iter()
        .skip(query.offset)
        .take(query.limit.unwrap_or(total))
        .collect();
    Ok(Json(json!({
        "channels": sliced,
        "total": total,
    }))
    .into_response())
}

async fn issue_channel_id(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    state
        .storage
        .get_room(&room_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({ "channelId": new_tsid() })).into_response())
}

async fn create_channel(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateChannelBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let room = state
        .storage
        .get_room(&room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let name = body.name.trim();
    if name.is_empty() || name.contains('\0') {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }

    let existing = state
        .storage
        .list_channels(&room.id, Some("active"))
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if existing.iter().any(|c| c.name == name) {
        return Err(AppError::new(
            DomainError::conflict("channel_name_conflict", "频道名称已存在"),
            rid,
        ));
    }

    let ch_id = body
        .channel_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(new_tsid);
    let channel = Channel {
        id: ch_id.clone(),
        room_id: room.id.clone(),
        name: name.to_string(),
        description: body.description,
        working_path: room.workspace_path.clone(),
        is_default: false,
        status: ChannelStatus::Active,
        workspace_kind: if body.use_worktree {
            WorkspaceKind::Worktree
        } else {
            WorkspaceKind::Existing
        },
        branch: None,
        base_branch: body.base_branch,
        base_commit: None,
        created_at: Some(Utc::now()),
        archived_at: None,
    };
    state.storage.insert_channel(&channel).await.map_err(|e| {
        let mapped = if e.code == "resource_conflict" {
            DomainError::conflict("channel_name_conflict", "频道名称已存在")
        } else {
            e
        };
        AppError::new(mapped, rid.clone())
    })?;
    ensure_human_member(&state, &room.id, &ch_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;

    Ok((StatusCode::CREATED, Json(channel)).into_response())
}

async fn get_channel(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if ch.working_path.is_empty() {
        if let Ok(room) = state.storage.get_room(&ch.room_id).await {
            ch.working_path = room.workspace_path;
        }
    }
    Ok(Json(ch).into_response())
}

async fn update_channel(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateChannelBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.validate_editable()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(name) = body.name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
        ch.name = trimmed.to_string();
    }
    if let Some(desc) = body.description {
        ch.description = desc;
    }
    state.storage.update_channel(&ch).await.map_err(|e| {
        let mapped = if e.code == "resource_conflict" {
            DomainError::conflict("channel_name_conflict", "频道名称已存在")
        } else {
            e
        };
        AppError::new(mapped, rid)
    })?;
    Ok(Json(ch).into_response())
}

async fn delete_channel(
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
    ch.validate_deletable()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    state
        .storage
        .delete_channel(&ch.room_id, &ch.id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn archive_channel(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if ch.is_default {
        return Err(AppError::new(
            DomainError::conflict("default_channel_archive_forbidden", "默认频道不能归档"),
            rid,
        ));
    }
    ch.status = ChannelStatus::Archived;
    ch.archived_at = Some(Utc::now());
    state
        .storage
        .update_channel(&ch)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(ch).into_response())
}

async fn unarchive_channel(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    raw_body: axum::body::Bytes,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if !raw_body.trim_ascii().is_empty() {
        let parsed: UnarchiveBody = serde_json::from_slice(&raw_body).map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?;
        if let Some(n) = parsed.name {
            if !n.trim().is_empty() {
                ch.name = n.trim().to_string();
            }
        }
    }
    ch.status = ChannelStatus::Active;
    ch.archived_at = None;
    state
        .storage
        .update_channel(&ch)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(ch).into_response())
}

async fn channel_worktree_preview(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "channelId": ch.id,
        "workspaceKind": ch.workspace_kind,
        "workingPath": ch.working_path,
        "branch": ch.branch,
        "canRemoveWorktree": false,
        "canDeleteBranch": false,
    }))
    .into_response())
}

async fn channel_clear(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "roomId": ch.room_id,
        "channelId": ch.id,
        "deletedMessages": 0,
        "deletedMembers": 0,
    }))
    .into_response())
}

async fn channel_snapshot(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Query(query): Query<SnapshotQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let messages = state
        .storage
        .select_message_window(
            &ch.room_id,
            &ch.id,
            &MessageFilter {
                member_id: query.member_id,
                keyword: query.keyword,
                before_seq: query.before_seq,
                limit: query.limit,
                ..Default::default()
            },
        )
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let cursor = state
        .storage
        .latest_event_id(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "channelId": ch.id,
        "members": members,
        "messages": messages,
        "eventCursor": cursor,
    }))
    .into_response())
}

async fn channel_metadata(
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
    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, true)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let sessions = state
        .storage
        .list_sessions(&ch.room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let active_deliveries = state
        .storage
        .count_active_deliveries(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let cursor = state
        .storage
        .latest_event_id(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "roomId": ch.room_id,
        "channelId": ch.id,
        "members": members,
        "sessions": sessions,
        "activeDeliveries": active_deliveries,
        "eventCursor": cursor,
    }))
    .into_response())
}

async fn channel_activity(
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
    let cursor = state
        .storage
        .latest_event_id(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let count = state
        .storage
        .count_messages(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "channelId": ch.id,
        "eventCursor": cursor,
        "messageCount": count,
    }))
    .into_response())
}

async fn channel_events(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Query(query): Query<EventsQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let events = state
        .storage
        .list_room_events_after(&ch.room_id, &ch.id, query.after_event_id, query.limit)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "events": events,
    }))
    .into_response())
}

async fn channel_skills(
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
    let mut cwd = ch.working_path;
    if cwd.is_empty() {
        if let Ok(room) = state.storage.get_room(&ch.room_id).await {
            cwd = room.workspace_path;
        }
    }
    let payload = state
        .runtime_adapter
        .list_channel_skills(&cwd)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let skills = payload.get("skills").cloned().unwrap_or_else(|| json!([]));
    Ok(Json(json!({
        "channelId": ch.id,
        "skills": skills,
    }))
    .into_response())
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/room", get(list_rooms).post(create_room))
        .route("/room/{room_id}", patch(update_room).delete(delete_room))
        .route(
            "/room/{room_id}/worktree-context",
            get(room_worktree_context),
        )
        .route(
            "/room/{room_id}/channel",
            get(list_channels).post(create_channel),
        )
        .route("/room/{room_id}/channel/issue-id", post(issue_channel_id))
        .route(
            "/channel/{channel_id}",
            get(get_channel)
                .patch(update_channel)
                .delete(delete_channel),
        )
        .route("/channel/{channel_id}/archive", post(archive_channel))
        .route("/channel/{channel_id}/unarchive", post(unarchive_channel))
        .route(
            "/channel/{channel_id}/worktree-removal-preview",
            get(channel_worktree_preview),
        )
        .route("/channel/{channel_id}/clear", post(channel_clear))
        .route("/channel/{channel_id}/snapshot", get(channel_snapshot))
        .route("/channel/{channel_id}/metadata", get(channel_metadata))
        .route("/channel/{channel_id}/activity", get(channel_activity))
        .route("/channel/{channel_id}/event", get(channel_events))
        .route("/channel/{channel_id}/skills", get(channel_skills))
        .route("/channel/message-heads", get(|| async { Json(json!([])) }))
}
