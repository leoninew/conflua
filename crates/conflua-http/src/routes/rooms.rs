use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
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
use conflua_domain::read_cursors::UpdateReadCursors;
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
    after_seq: Option<i64>,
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

async fn build_activity_fields(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<(serde_json::Value, i64), DomainError> {
    let statuses = state
        .storage
        .delivery_status_counts(room_id, channel_id)
        .await?;
    let total = state.storage.count_messages(room_id, channel_id).await?;
    let event_id = state.storage.latest_event_id(room_id, channel_id).await?;
    let summary = json!({
        "totalMessages": total,
        "queuedCount": statuses.get("queued").copied().unwrap_or(0),
        "receivedCount": statuses.get("received").copied().unwrap_or(0),
        "pendingCount": statuses.get("pending").copied().unwrap_or(0),
        "submittingCount": statuses.get("submitting").copied().unwrap_or(0),
        "rejectedCount": statuses.get("rejected").copied().unwrap_or(0),
        "unknownCount": statuses.get("unknown").copied().unwrap_or(0),
    });
    Ok((summary, event_id))
}

async fn build_metadata_object(
    state: &AppState,
    ch: &Channel,
) -> Result<serde_json::Map<String, serde_json::Value>, DomainError> {
    let room = state.storage.get_room(&ch.room_id).await?;
    let (summary, event_id) = build_activity_fields(state, &ch.room_id, &ch.id).await?;
    let mut groups = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await?;
    groups.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    let group_nodes: Vec<serde_json::Value> = groups
        .into_iter()
        .map(|g| {
            json!({
                "id": g.id,
                "name": g.name,
                "parentGroupId": g.parent_group_id,
            })
        })
        .collect();
    let members = state
        .storage
        .list_members(&ch.room_id, &ch.id, true)
        .await?;
    let sessions = state.storage.list_sessions(&ch.room_id).await?;
    let room_channels = state.storage.list_channels(&ch.room_id, None).await?;
    let mut joined_by_session: std::collections::HashMap<String, Vec<serde_json::Value>> =
        std::collections::HashMap::new();
    for channel in &room_channels {
        let ch_members = if channel.id == ch.id {
            members
                .iter()
                .filter(|m| m.deleted_at.is_none())
                .cloned()
                .collect()
        } else {
            state
                .storage
                .list_members(&ch.room_id, &channel.id, false)
                .await?
        };
        let mut seen_sessions = std::collections::HashSet::new();
        for member in ch_members {
            if let Some(sid) = member.session_id {
                if seen_sessions.insert(sid.clone()) {
                    joined_by_session.entry(sid).or_default().push(json!({
                        "id": channel.id,
                        "name": channel.name,
                        "isDefault": channel.is_default,
                        "workspaceKind": channel.workspace_kind,
                    }));
                }
            }
        }
    }
    let session_values: Vec<serde_json::Value> = sessions
        .into_iter()
        .map(|s| {
            let joined = joined_by_session.remove(&s.id).unwrap_or_default();
            let mut val = serde_json::to_value(&s).unwrap_or_else(|_| json!({}));
            if let Some(obj) = val.as_object_mut() {
                obj.insert("joinedChannels".into(), json!(joined));
            }
            val
        })
        .collect();

    let mut map = serde_json::Map::new();
    map.insert(
        "room".into(),
        serde_json::to_value(room).unwrap_or(json!({})),
    );
    map.insert("groups".into(), json!(group_nodes));
    map.insert(
        "members".into(),
        serde_json::to_value(members).unwrap_or(json!([])),
    );
    map.insert("sessions".into(), json!(session_values));
    map.insert("summary".into(), summary);
    map.insert("eventId".into(), json!(event_id));
    Ok(map)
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
    let mut map = build_metadata_object(&state, &ch)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let limit = query.limit.clamp(1, 200);
    let mut messages = state
        .storage
        .select_message_window(
            &ch.room_id,
            &ch.id,
            &MessageFilter {
                member_id: query.member_id,
                keyword: query.keyword,
                before_seq: query.before_seq,
                after_seq: query.after_seq,
                limit: (limit + 1).min(200),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let has_more = messages.len() > limit as usize;
    if has_more {
        let excess = messages.len() - limit as usize;
        messages.drain(..excess);
    }
    let next_before_seq = if has_more {
        messages.first().map(|m| m.seq)
    } else {
        None
    };

    map.insert(
        "messages".into(),
        serde_json::to_value(&messages).unwrap_or(json!([])),
    );
    map.insert("hasMore".into(), json!(has_more));
    map.insert("nextBeforeSeq".into(), json!(next_before_seq));
    map.insert("hasNewer".into(), json!(false));
    map.insert("nextAfterSeq".into(), serde_json::Value::Null);
    map.insert("channelId".into(), json!(ch.id));
    map.insert("workingPath".into(), json!(ch.working_path));
    map.insert("status".into(), json!(ch.status));
    map.insert("archivedAt".into(), json!(ch.archived_at));

    Ok(Json(serde_json::Value::Object(map)).into_response())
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
    let map = build_metadata_object(&state, &ch)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(serde_json::Value::Object(map)).into_response())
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
    let (summary, event_id) = build_activity_fields(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({
        "summary": summary,
        "eventId": event_id,
    }))
    .into_response())
}

async fn fetch_channel_events_page(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
    after_event_id: i64,
    limit: i64,
) -> Result<(serde_json::Value, i64, bool, bool), DomainError> {
    let limit = limit.clamp(1, 200);
    let clear_after = state
        .storage
        .has_clear_event_after(room_id, channel_id, after_event_id)
        .await?;
    let missing_cursor = if after_event_id > 0 {
        !state
            .storage
            .room_event_exists(room_id, after_event_id)
            .await?
    } else {
        false
    };
    if clear_after || missing_cursor {
        let latest = state.storage.latest_event_id(room_id, channel_id).await?;
        let payload = json!({
            "events": [],
            "nextEventId": latest,
            "hasMore": false,
            "resyncRequired": true,
        });
        return Ok((payload, latest, false, true));
    }
    let mut rows = state
        .storage
        .list_room_events_after(room_id, channel_id, after_event_id, (limit + 1).min(200))
        .await?;
    let has_more = rows.len() > limit as usize;
    if has_more {
        rows.truncate(limit as usize);
    }
    let next_event_id = rows.last().map(|e| e.event_id).unwrap_or(after_event_id);
    let payload = json!({
        "events": rows,
        "nextEventId": next_event_id,
        "hasMore": has_more,
        "resyncRequired": false,
    });
    Ok((payload, next_event_id, has_more, false))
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
    let (payload, _, _, _) = fetch_channel_events_page(
        &state,
        &ch.room_id,
        &ch.id,
        query.after_event_id,
        query.limit,
    )
    .await
    .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(payload).into_response())
}

async fn channel_event_stream(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Query(query): Query<EventsQuery>,
    ws: WebSocketUpgrade,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if query.after_event_id < 0 {
        return Err(AppError::new(
            DomainError::invalid_input("invalid_cursor", "after_event_id must be >= 0"),
            rid,
        ));
    }
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let room_id = ch.room_id;
    let ch_id = ch.id;
    let initial_after = query.after_event_id;
    let limit = query.limit.clamp(1, 200);
    Ok(ws
        .on_upgrade(move |socket| {
            run_channel_event_stream(socket, state, room_id, ch_id, initial_after, limit)
        })
        .into_response())
}

async fn run_channel_event_stream(
    mut socket: WebSocket,
    state: AppState,
    room_id: String,
    channel_id: String,
    mut after_event_id: i64,
    limit: i64,
) {
    loop {
        let (payload, next_event_id, has_more, resync_required) = match fetch_channel_events_page(
            &state,
            &room_id,
            &channel_id,
            after_event_id,
            limit,
        )
        .await
        {
            Ok(page) => page,
            Err(err) => {
                tracing::warn!(room = %room_id, channel = %channel_id, error = %err, "room event stream query failed");
                let _ = socket.send(WsMessage::Close(None)).await;
                return;
            }
        };
        let Ok(text) = serde_json::to_string(&payload) else {
            let _ = socket.send(WsMessage::Close(None)).await;
            return;
        };
        if socket.send(WsMessage::Text(text.into())).await.is_err() {
            return;
        }
        if resync_required {
            let _ = socket.send(WsMessage::Close(None)).await;
            return;
        }
        after_event_id = next_event_id;
        if !has_more {
            match tokio::time::timeout(std::time::Duration::from_secs(1), socket.recv()).await {
                Ok(Some(Ok(WsMessage::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => return,
                Ok(Some(Ok(WsMessage::Ping(bytes)))) => {
                    if socket.send(WsMessage::Pong(bytes)).await.is_err() {
                        return;
                    }
                }
                Ok(Some(Ok(_))) | Err(_) => {}
            }
        }
    }
}

async fn channel_message_heads(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let (rows, has_active_agents) = state
        .storage
        .list_channel_message_heads_summary()
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let attached = state
        .read_cursors
        .attach_seen_seqs(&rows)
        .map_err(|e| AppError::new(e, rid))?;
    let heads: Vec<serde_json::Value> = attached
        .into_iter()
        .map(|head| {
            json!({
                "roomId": head.room_id,
                "channelId": head.channel_id,
                "latestSeq": head.latest_seq,
                "seenSeq": head.seen_seq,
            })
        })
        .collect();
    let mut resp = Json(heads).into_response();
    resp.headers_mut().insert(
        axum::http::header::HeaderName::from_static("x-conflua-active-agents"),
        axum::http::HeaderValue::from_static(if has_active_agents { "1" } else { "0" }),
    );
    Ok(resp)
}

async fn update_read_cursors(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateReadCursors>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let updated = state
        .read_cursors
        .update(body)
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(updated).into_response())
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
    let errors = payload.get("errors").cloned().unwrap_or_else(|| json!([]));
    Ok(Json(json!({
        "skills": skills,
        "errors": errors,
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
        .route(
            "/channel/{channel_id}/event/stream",
            get(channel_event_stream),
        )
        .route("/channel/{channel_id}/skills", get(channel_skills))
        .route("/channel/message-heads", get(channel_message_heads))
        .route("/channel/read-cursors", patch(update_read_cursors))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use conflua_domain::models::{Message, Session};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use serde_json::Value;
    use tempfile::tempdir;
    use tower::ServiceExt as _;

    use crate::{build_app, AppConfig};

    async fn read_json(resp: axum::response::Response) -> Value {
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn setup_app() -> (tempfile::TempDir, Storage, axum::Router) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("http-read-cursors.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let state = AppState::new(cfg, storage.clone()).unwrap();
        let app = build_app(state);
        (dir, storage, app)
    }

    #[tokio::test]
    async fn message_heads_and_read_cursors_http_contract_end_to_end() {
        let (dir, storage, app) = setup_app().await;
        let now = Utc::now();

        let room_id = "r_http_1".to_string();
        let ch_a = "c_http_a".to_string();
        let ch_b = "c_http_b".to_string();
        let ch_c = "c_http_c".to_string();
        let ch_archived = "c_http_archived".to_string();

        storage
            .insert_room(&Room {
                id: room_id.clone(),
                name: "HTTP Room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();

        for (cid, name, is_default, status) in [
            (&ch_a, "默认", true, ChannelStatus::Active),
            (&ch_b, "空频道", false, ChannelStatus::Active),
            (&ch_archived, "已归档", false, ChannelStatus::Archived),
        ] {
            storage
                .insert_channel(&Channel {
                    id: cid.clone(),
                    room_id: room_id.clone(),
                    name: name.into(),
                    description: String::new(),
                    working_path: dir.path().to_string_lossy().to_string(),
                    is_default,
                    status,
                    workspace_kind: WorkspaceKind::Existing,
                    branch: None,
                    base_branch: None,
                    base_commit: None,
                    created_at: Some(now),
                    archived_at: if status == ChannelStatus::Archived {
                        Some(now)
                    } else {
                        None
                    },
                })
                .await
                .unwrap();
        }

        storage
            .upsert_session(
                &room_id,
                &Session {
                    id: "sess-a".into(),
                    name: "后端".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();

        storage
            .insert_member(
                &room_id,
                &ch_a,
                &Member {
                    id: "human-a".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: String::new(),
                    observed_at: Some(now),
                    deleted_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                &room_id,
                &ch_a,
                &Member {
                    id: "agent-a".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-a".into()),
                    group_id: None,
                    name: "后端".into(),
                    initials: "后".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: String::new(),
                    observed_at: Some(now),
                    deleted_at: None,
                },
            )
            .await
            .unwrap();

        let mk_msg = |id: &str, sender: &str| Message {
            id: id.into(),
            publication_id: None,
            seq: 0,
            sender_id: sender.into(),
            sender_name: sender.into(),
            content: "hello".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![],
        };
        // Agent msg seq=1, Human msg seq=2 -> latestSeq must stay 1
        storage
            .publish_message_atomic(&room_id, &ch_a, &mut mk_msg("m1", "agent-a"))
            .await
            .unwrap();
        storage
            .publish_message_atomic(&room_id, &ch_a, &mut mk_msg("m2", "human-a"))
            .await
            .unwrap();

        let cursors_file = dir.path().join("read-cursors.json");
        assert!(!cursors_file.exists());

        // 1. First GET establishes baseline and returns real x-conflua-active-agents = "1"
        let first = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/channel/message-heads")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(
            first
                .headers()
                .get("x-conflua-active-agents")
                .and_then(|v| v.to_str().ok()),
            Some("1")
        );
        let first_body = read_json(first).await;
        assert_eq!(
            first_body,
            json!([
                {"roomId": room_id, "channelId": ch_a, "latestSeq": 1, "seenSeq": 1},
                {"roomId": room_id, "channelId": ch_b, "latestSeq": 0, "seenSeq": 0},
            ])
        );
        assert!(cursors_file.is_file());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(&cursors_file).unwrap()).unwrap();
        assert_eq!(
            saved,
            json!({
                "version": 1,
                "initialized": true,
                "channels": { room_id.clone(): { ch_a.clone(): 1 } }
            })
        );

        // 2. New agent message in ch_a + brand new channel ch_c with agent message
        storage
            .publish_message_atomic(&room_id, &ch_a, &mut mk_msg("m3", "agent-a"))
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: ch_c.clone(),
                room_id: room_id.clone(),
                name: "新频道".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: false,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now + chrono::Duration::seconds(1)),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_member(
                &room_id,
                &ch_c,
                &Member {
                    id: "agent-c".into(),
                    kind: MemberKind::Agent,
                    session_id: None,
                    group_id: None,
                    name: "前端".into(),
                    initials: "前".into(),
                    presence: Presence::Offline,
                    activity: String::new(),
                    activity_source: String::new(),
                    observed_at: Some(now),
                    deleted_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .publish_message_atomic(&room_id, &ch_c, &mut mk_msg("mc1", "agent-c"))
            .await
            .unwrap();

        let second = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/channel/message-heads")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(second.status(), StatusCode::OK);
        assert_eq!(
            read_json(second).await,
            json!([
                {"roomId": room_id, "channelId": ch_a, "latestSeq": 3, "seenSeq": 1},
                {"roomId": room_id, "channelId": ch_b, "latestSeq": 0, "seenSeq": 0},
                {"roomId": room_id, "channelId": ch_c, "latestSeq": 1, "seenSeq": 0},
            ])
        );

        // 3. PATCH /api/channel/read-cursors merges monotonically and returns updated entries
        let patch_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/channel/read-cursors")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "cursors": [
                                {"roomId": room_id, "channelId": ch_a, "seenSeq": 3},
                                {"room_id": room_id, "channel_id": ch_c, "seen_seq": 1},
                                {"roomId": room_id, "channelId": ch_a, "seenSeq": 2},
                            ]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patch_resp.status(), StatusCode::OK);
        assert_eq!(
            read_json(patch_resp).await,
            json!({
                "updated": [
                    {"roomId": room_id, "channelId": ch_a, "seenSeq": 3},
                    {"roomId": room_id, "channelId": ch_c, "seenSeq": 1},
                ]
            })
        );

        // Lower value does not regress
        let lower_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri("/api/channel/read-cursors")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": 1}]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(lower_resp.status(), StatusCode::OK);
        assert_eq!(
            read_json(lower_resp).await,
            json!({"updated": [{"roomId": room_id, "channelId": ch_a, "seenSeq": 3}]})
        );

        // 4. PATCH /api/channel/{channel_id} still works with zero route conflict
        let rename_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/channel/{ch_b}"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"name": "重命名频道"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rename_resp.status(), StatusCode::OK);
        assert_eq!(read_json(rename_resp).await["name"], "重命名频道");

        // 5. Validation errors return 422 validation_error
        for bad_body in [
            json!({}),
            json!({"cursors": []}),
            json!({"cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": true}]}),
            json!({"cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": -1}]}),
            json!({"cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": 1}], "extra": 1}),
            json!({"cursors": [{"roomId": "bad\nroom", "channelId": ch_a, "seenSeq": 1}]}),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("PATCH")
                        .uri("/api/channel/read-cursors")
                        .header("content-type", "application/json")
                        .body(Body::from(bad_body.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(read_json(resp).await["code"], "validation_error");
        }

        // 6. Corrupt file on disk degrades GET to latestSeq without overwriting
        let corrupt_raw = "{broken-json";
        std::fs::write(&cursors_file, corrupt_raw).unwrap();
        let degraded = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/channel/message-heads")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(degraded.status(), StatusCode::OK);
        assert_eq!(
            read_json(degraded).await,
            json!([
                {"roomId": room_id, "channelId": ch_a, "latestSeq": 3, "seenSeq": 3},
                {"roomId": room_id, "channelId": ch_b, "latestSeq": 0, "seenSeq": 0},
                {"roomId": room_id, "channelId": ch_c, "latestSeq": 1, "seenSeq": 1},
            ])
        );
        assert_eq!(std::fs::read_to_string(&cursors_file).unwrap(), corrupt_raw);

        // 7. Save failure returns 503 read_cursors_save_failed
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
            let err_resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("PATCH")
                        .uri("/api/channel/read-cursors")
                        .header("content-type", "application/json")
                        .body(Body::from(
                            json!({
                                "cursors": [{"roomId": room_id, "channelId": ch_a, "seenSeq": 99}]
                            })
                            .to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(err_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                read_json(err_resp).await["code"],
                "read_cursors_save_failed"
            );
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        storage.pool().close().await;
    }
}
