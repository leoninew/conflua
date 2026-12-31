use axum::extract::ws::{CloseFrame, Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Extension, Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::models::{
    Channel, ChannelStatus, Member, MemberKind, Presence, Room, WorkspaceKind,
};
use conflua_domain::read_cursors::UpdateReadCursors;
use conflua_domain::tsid::new_tsid;
use conflua_storage::MessageFilter;
use conflua_workspace::{
    normalize_workspace_identity, normalize_workspace_path, normalize_worktree_base_branch,
    normalize_worktree_name, GitWorktreeDriver, WorktreeRemovalState,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{
    deserialize_some, get_req_id, project_messages_images, validate_caller_session, AppError,
    AppResult, ImagePathMode, JsonBody, OptionalJsonBody, QueryParams, RequestId,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateRoomBody {
    name: String,
    #[serde(alias = "workspace_path")]
    workspace_path: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateRoomBody {
    name: String,
    #[serde(default, alias = "workspace_path")]
    workspace_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeleteCloseQuery {
    #[serde(default = "default_true", alias = "closeSession")]
    close_session: bool,
}

#[derive(Debug, Deserialize)]
struct DeleteChannelQuery {
    #[serde(default = "default_true", alias = "closeSession")]
    close_session: bool,
    #[serde(default, alias = "removeWorktree")]
    remove_worktree: bool,
    #[serde(default, alias = "deleteBranch")]
    delete_branch: bool,
    #[serde(default, alias = "forceDeleteBranch")]
    force_delete_branch: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct ListChannelsQuery {
    #[serde(default = "default_active")]
    status: String,
    keyword: Option<String>,
    limit: Option<i64>,
    #[serde(default)]
    offset: i64,
}

fn default_active() -> String {
    "active".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateChannelBody {
    #[serde(default, alias = "channel_id")]
    channel_id: Option<String>,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default, alias = "use_worktree")]
    use_worktree: bool,
    #[serde(default, alias = "worktree_name")]
    worktree_name: Option<String>,
    #[serde(default, alias = "base_branch")]
    base_branch: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateChannelBody {
    name: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ArchiveChannelBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
    #[serde(default = "default_true", alias = "close_session")]
    close_session: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UnarchiveBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
}

struct SessionCloseFailureInfo {
    session_id: String,
    code: String,
    is_unknown: bool,
}

fn serialize_session_close_failures(failures: &[SessionCloseFailureInfo]) -> Value {
    let items: Vec<Value> = failures
        .iter()
        .map(|f| {
            json!({
                "sessionId": f.session_id,
                "code": f.code,
                "status": if f.is_unknown { "unknown" } else { "rejected" },
                "bindings": [],
            })
        })
        .collect();
    Value::Array(items)
}

fn validate_channel_name_value(raw: &str) -> Result<String, DomainError> {
    if raw.contains('\0') || raw.chars().count() > 40 {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_optional_channel_name_patch(
    raw: Option<Option<String>>,
) -> Result<Option<String>, DomainError> {
    match raw {
        None => Ok(None),
        Some(None) => Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        )),
        Some(Some(value)) => validate_channel_name_value(&value).map(Some),
    }
}

async fn fill_channel_working_path(state: &AppState, ch: &mut Channel) {
    if ch.working_path.is_empty() {
        if let Ok(room) = state.storage.get_room(&ch.room_id).await {
            ch.working_path = room.workspace_path;
        }
    }
}

async fn close_unreferenced_sessions(
    state: &AppState,
    session_ids: &[String],
) -> (Vec<String>, Vec<SessionCloseFailureInfo>) {
    let mut closed = Vec::new();
    let mut failures = Vec::new();
    for sid in session_ids {
        match state.storage.has_active_session_bindings(sid).await {
            Ok(true) => continue,
            Ok(false) => {}
            Err(err) => {
                failures.push(SessionCloseFailureInfo {
                    session_id: sid.clone(),
                    code: err.code,
                    is_unknown: true,
                });
                continue;
            }
        }
        if let Ok(Some(runtime)) = state.storage.find_session_runtime(sid).await {
            let trimmed = runtime.trim();
            if !trimmed.is_empty() {
                state.runtime_adapter.remember_session_runtime(sid, trimmed);
            }
        }
        match state.runtime_adapter.close_session(sid).await {
            Ok(_) => closed.push(sid.clone()),
            Err(err)
                if err.code == "session_not_found" || err.kind == DomainErrorKind::NotFound =>
            {
                closed.push(sid.clone());
            }
            Err(err) => {
                let is_unknown = matches!(
                    err.kind,
                    DomainErrorKind::Unavailable | DomainErrorKind::Internal
                ) || err.code == "session_close_unknown";
                failures.push(SessionCloseFailureInfo {
                    session_id: sid.clone(),
                    code: err.code,
                    is_unknown,
                });
            }
        }
    }
    (closed, failures)
}

fn validate_worktree_removal_preview(
    preview: &WorktreeRemovalState,
    branch_name: Option<&str>,
    delete_branch: bool,
    force_delete_branch: bool,
) -> Result<(), DomainError> {
    if !preview.can_remove_worktree {
        return Err(match preview.worktree_block_reason.as_deref() {
            Some("worktree_dirty") => DomainError::conflict(
                "worktree_dirty",
                "Worktree 存在未提交或未跟踪改动，已拦截删除",
            ),
            Some("worktree_identity_mismatch") => DomainError::conflict(
                "worktree_identity_mismatch",
                "Worktree 身份不匹配，已拦截删除",
            ),
            Some("worktree_git_unavailable") => {
                DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
            }
            _ => DomainError::invalid_input("worktree_git_failed", "Git 操作失败，请核对仓库状态"),
        });
    }

    if delete_branch && preview.branch_exists {
        if !preview.can_delete_branch {
            return Err(match preview.branch_block_reason.as_deref() {
                Some("worktree_branch_switched") => DomainError::conflict(
                    "worktree_branch_switched",
                    "Worktree 当前已切换到其他分支，已拦截删除频道分支",
                ),
                Some("worktree_branch_in_use") => DomainError::conflict(
                    "worktree_branch_in_use",
                    "频道分支正在其他 worktree 中使用，无法删除",
                ),
                Some("worktree_git_unavailable") => {
                    DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                }
                _ => DomainError::invalid_input(
                    "worktree_git_failed",
                    "Git 操作失败，请核对仓库状态",
                ),
            });
        }
        if preview.requires_force_delete_branch && !force_delete_branch {
            return Err(DomainError::conflict(
                "worktree_branch_unmerged",
                format!(
                    "分支 {} 仍有 {} 个未合并提交，请确认强制删除",
                    branch_name.unwrap_or(""),
                    preview.unmerged_commit_count
                ),
            ));
        }
    }
    Ok(())
}

struct SnapshotQuery {
    member_id: Option<String>,
    keyword: Option<String>,
    before_seq: Option<i64>,
    after_seq: Option<i64>,
    around_seq: Option<i64>,
    limit: i64,
}

fn parse_snapshot_query(
    raw: &std::collections::HashMap<String, String>,
) -> Result<SnapshotQuery, DomainError> {
    let parse_opt_pos_i64 = |key: &str| -> Result<Option<i64>, DomainError> {
        let Some(val) = raw.get(key) else {
            return Ok(None);
        };
        let n = val
            .trim()
            .parse::<i64>()
            .map_err(|_| DomainError::invalid_input("validation_error", "Validation error"))?;
        if n < 1 {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        Ok(Some(n))
    };

    let member_id = raw.get("member_id").cloned();
    let keyword = match raw.get("keyword") {
        Some(k) => {
            if k.contains('\0') || k.chars().count() > 200 {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "Validation error",
                ));
            }
            Some(k.clone())
        }
        None => None,
    };
    let before_seq = parse_opt_pos_i64("before_seq")?;
    let after_seq = parse_opt_pos_i64("after_seq")?;
    let around_seq = parse_opt_pos_i64("around_seq")?;
    let cursor_count = usize::from(before_seq.is_some())
        + usize::from(after_seq.is_some())
        + usize::from(around_seq.is_some());
    if cursor_count > 1 {
        return Err(DomainError::invalid_input(
            "validation_error",
            "before_seq、after_seq、around_seq 只能指定一个",
        ));
    }
    let limit = match raw.get("limit") {
        Some(v) => {
            let n = v
                .trim()
                .parse::<i64>()
                .map_err(|_| DomainError::invalid_input("validation_error", "Validation error"))?;
            if !(1..=200).contains(&n) {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "Validation error",
                ));
            }
            n
        }
        None => default_limit_50(),
    };

    Ok(SnapshotQuery {
        member_id,
        keyword,
        before_seq,
        after_seq,
        around_seq,
        limit,
    })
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

fn build_fixed_human_member() -> Member {
    Member {
        id: new_tsid(),
        kind: MemberKind::Human,
        session_id: None,
        group_id: None,
        name: "用户".to_string(),
        initials: "用户".to_string(),
        presence: Presence::Available,
        activity: String::new(),
        activity_source: "user".to_string(),
        observed_at: None,
        deleted_at: None,
        hosting_mode: conflua_domain::models::HostingMode::Managed,
        last_external_seen_at: None,
    }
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
    let human = build_fixed_human_member();
    state
        .storage
        .insert_member(room_id, channel_id, &human)
        .await
}

async fn list_rooms(State(state): State<AppState>, ext: Option<Extension<RequestId>>) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let mut rooms = state
        .storage
        .list_rooms()
        .await
        .map_err(|e| AppError::new(e, rid))?;
    state.attach_rooms_repository_keys_async(&mut rooms).await;
    Ok(Json(rooms).into_response())
}

async fn create_room(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateRoomBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if body.name.contains('\0') || body.name.chars().count() > 80 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    if body.workspace_path.contains('\0')
        || body.workspace_path.is_empty()
        || body.workspace_path.chars().count() > 500
        || body.workspace_path.trim().is_empty()
    {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let ws_norm = normalize_workspace_path(&body.workspace_path)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let ws_identity = normalize_workspace_identity(&ws_norm);
    let now = Utc::now();
    let mut room = Room {
        id: new_tsid(),
        name: name.to_string(),
        workspace_path: ws_norm.clone(),
        raw_workspace_path: body.workspace_path,
        description: String::new(),
        created_at: Some(now),
        archived_at: None,
        repository_key: None,
    };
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
    let human = build_fixed_human_member();
    state
        .storage
        .create_room_atomic(&room, &default_ch, &human, &ws_identity)
        .await
        .map_err(|e| AppError::new(e, rid))?;

    state
        .attach_room_repository_key_fresh_async(&mut room)
        .await;
    Ok((StatusCode::CREATED, Json(room)).into_response())
}

async fn update_room(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateRoomBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if body.name.contains('\0') || body.name.chars().count() > 80 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let name_trimmed = body.name.trim();
    if name_trimmed.is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }

    let mut room = state
        .storage
        .get_room(&room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    room.name = name_trimmed.to_string();

    let mut ws_identity: Option<String> = None;
    if let Some(ws) = body.workspace_path {
        if ws.contains('\0') || ws.is_empty() || ws.chars().count() > 500 || ws.trim().is_empty() {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
        let ws_norm = normalize_workspace_path(&ws).map_err(|e| AppError::new(e, rid.clone()))?;
        ws_identity = Some(normalize_workspace_identity(&ws_norm));
        room.raw_workspace_path = ws;
        room.workspace_path = ws_norm;
    }

    state
        .storage
        .update_room_atomic(&room, ws_identity.as_deref())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    state
        .attach_room_repository_key_fresh_async(&mut room)
        .await;
    Ok(Json(room).into_response())
}

async fn delete_room(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(query): QueryParams<DeleteCloseQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let session_ids = state
        .storage
        .delete_room_atomic(&room_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if query.close_session && !session_ids.is_empty() {
        let (_closed, failures) = close_unreferenced_sessions(&state, &session_ids).await;
        if !failures.is_empty() {
            let unknown = failures.iter().any(|f| f.is_unknown);
            let err = if unknown {
                DomainError::unavailable(
                    "room_delete_partial",
                    "聊天室已删除，但部分关联会话未能确认关闭",
                )
            } else {
                DomainError::conflict(
                    "room_delete_partial",
                    "聊天室已删除，但部分关联会话未能确认关闭",
                )
            }
            .with_extra("outcome", json!("partial"))
            .with_extra("roomId", json!(room_id))
            .with_extra(
                "sessionCloseFailures",
                serialize_session_close_failures(&failures),
            );
            return Err(AppError::new(err, rid));
        }
    }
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
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let source = room.workspace_path;
    let ctx =
        tokio::task::spawn_blocking(move || GitWorktreeDriver::default().worktree_context(&source))
            .await
            .map_err(|err| {
                AppError::new(
                    DomainError::internal("internal_error", format!("worktree task failed: {err}")),
                    rid,
                )
            })?;
    Ok(Json(ctx).into_response())
}

async fn list_channels(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(query): QueryParams<ListChannelsQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if !matches!(query.status.as_str(), "active" | "archived" | "all") {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    if query.offset < 0 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    if let Some(lim) = query.limit {
        if !(1..=200).contains(&lim) {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
    }
    let keyword_trimmed = match query.keyword.as_deref() {
        Some(kw) => {
            if kw.contains('\0') || kw.chars().count() > 200 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let t = kw.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_lowercase())
            }
        }
        None => None,
    };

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
    if let Some(lower) = keyword_trimmed {
        channels.retain(|c| c.name.to_lowercase().contains(&lower));
    }
    let total = channels.len();
    let offset = query.offset as usize;
    let take_len = query.limit.map(|l| l as usize).unwrap_or(total);
    let sliced: Vec<Channel> = channels.into_iter().skip(offset).take(take_len).collect();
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
    let name =
        validate_channel_name_value(&body.name).map_err(|e| AppError::new(e, rid.clone()))?;
    if body.description.contains('\0') || body.description.chars().count() > 300 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    if body
        .worktree_name
        .as_deref()
        .is_some_and(|s| s.contains('\0'))
        || body
            .base_branch
            .as_deref()
            .is_some_and(|s| s.contains('\0'))
    {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }

    let raw_wt_name = body
        .worktree_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if raw_wt_name.is_some() && !body.use_worktree {
        return Err(AppError::new(
            DomainError::invalid_input(
                "worktree_name_requires_worktree",
                "仅在创建 worktree 时可指定短名",
            ),
            rid,
        ));
    }
    let raw_base_branch = body
        .base_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if raw_base_branch.is_some() && !body.use_worktree {
        return Err(AppError::new(
            DomainError::invalid_input(
                "worktree_base_branch_requires_worktree",
                "仅在创建 worktree 时可指定基准分支",
            ),
            rid,
        ));
    }

    let explicit_slug = match raw_wt_name {
        Some(v) => Some(normalize_worktree_name(v).map_err(|e| AppError::new(e, rid.clone()))?),
        None => None,
    };
    let explicit_base = match raw_base_branch {
        Some(v) => {
            Some(normalize_worktree_base_branch(v).map_err(|e| AppError::new(e, rid.clone()))?)
        }
        None => None,
    };

    let ch_id = match body.channel_id {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            trimmed.to_string()
        }
        None => new_tsid(),
    };

    let room = state
        .storage
        .get_room(&room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    if state
        .storage
        .channel_exists_any(&room.id, &ch_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
    {
        return Err(AppError::new(
            DomainError::conflict("channel_id_conflict", "频道编号已被使用"),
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

    let mut working_path = normalize_workspace_path(&room.workspace_path)
        .unwrap_or_else(|_| room.workspace_path.clone());
    let mut branch: Option<String> = None;
    let mut base_branch: Option<String> = None;
    let mut base_commit: Option<String> = None;
    let mut created_worktree: Option<(String, String)> = None;

    if body.use_worktree {
        let existing_paths = state
            .storage
            .list_all_workspace_paths()
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        let source = room.workspace_path.clone();
        let ch_name = name.clone();
        let wt_res = tokio::task::spawn_blocking(move || {
            GitWorktreeDriver::default().create_worktree(
                &source,
                &ch_name,
                explicit_slug.as_deref(),
                explicit_base.as_deref(),
                &existing_paths,
            )
        })
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("worktree task failed: {err}")),
                rid.clone(),
            )
        })?
        .map_err(|e| AppError::new(e, rid.clone()))?;

        working_path = wt_res.working_path.clone();
        branch = Some(wt_res.branch.clone());
        base_branch = wt_res.base_branch;
        base_commit = Some(wt_res.base_commit);
        created_worktree = Some((wt_res.working_path, wt_res.branch));
    }

    let channel = Channel {
        id: ch_id.clone(),
        room_id: room.id.clone(),
        name,
        description: body.description,
        working_path,
        is_default: false,
        status: ChannelStatus::Active,
        workspace_kind: if body.use_worktree {
            WorkspaceKind::Worktree
        } else {
            WorkspaceKind::Existing
        },
        branch,
        base_branch,
        base_commit,
        created_at: Some(Utc::now()),
        archived_at: None,
    };

    if let Err(err) = state.storage.insert_channel(&channel).await {
        if let Some((wt_path, wt_branch)) = created_worktree {
            let source = room.workspace_path.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let driver = GitWorktreeDriver::default();
                let _ = driver.remove_worktree(&source, &wt_path);
                let _ = driver.delete_branch(&source, &wt_branch, true, None);
            })
            .await;
        }
        let mapped = if err.code == "resource_conflict" {
            let id_taken = state
                .storage
                .channel_exists_any(&room.id, &ch_id)
                .await
                .unwrap_or(false);
            if id_taken {
                DomainError::conflict("channel_id_conflict", "频道编号已被使用")
            } else {
                DomainError::conflict("channel_name_conflict", "频道名称已存在")
            }
        } else {
            err
        };
        return Err(AppError::new(mapped, rid));
    }

    if let Err(err) = ensure_human_member(&state, &room.id, &ch_id).await {
        let _ = state
            .storage
            .delete_channel(&room.id, &ch_id, Utc::now())
            .await;
        if let Some((wt_path, wt_branch)) = created_worktree {
            let source = room.workspace_path.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let driver = GitWorktreeDriver::default();
                let _ = driver.remove_worktree(&source, &wt_path);
                let _ = driver.delete_branch(&source, &wt_branch, true, None);
            })
            .await;
        }
        return Err(AppError::new(err, rid));
    }

    let _ = state
        .storage
        .append_directory_events(&room.id, &ch_id)
        .await;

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
    let name =
        validate_channel_name_value(&body.name).map_err(|e| AppError::new(e, rid.clone()))?;
    if body.description.contains('\0') || body.description.chars().count() > 300 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.validate_editable()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.name = name;
    ch.description = body.description;
    state.storage.update_channel(&ch).await.map_err(|e| {
        let mapped = if e.code == "resource_conflict" {
            DomainError::conflict("channel_name_conflict", "频道名称已存在")
        } else {
            e
        };
        AppError::new(mapped, rid)
    })?;
    let _ = state
        .storage
        .append_directory_events(&ch.room_id, &ch.id)
        .await;
    fill_channel_working_path(&state, &mut ch).await;
    Ok(Json(ch).into_response())
}

async fn delete_channel(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    QueryParams(query): QueryParams<DeleteChannelQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if query.force_delete_branch && !query.delete_branch {
        return Err(AppError::new(
            DomainError::invalid_input(
                "worktree_force_delete_requires_delete_branch",
                "强制删除分支需要先启用删除分支",
            ),
            rid,
        ));
    }
    if query.delete_branch && !query.remove_worktree {
        return Err(AppError::new(
            DomainError::invalid_input(
                "worktree_delete_branch_requires_remove_worktree",
                "删除分支需要先移除 Git worktree 目录",
            ),
            rid,
        ));
    }

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.validate_deletable()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let room = state
        .storage
        .get_room(&ch.room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let mut should_delete_branch = false;
    let mut safe_verified_tip: Option<String> = None;

    if query.remove_worktree {
        if ch.workspace_kind != WorkspaceKind::Worktree {
            return Err(AppError::new(
                DomainError::invalid_input("channel_not_worktree", "该频道不是 Git worktree 频道"),
                rid,
            ));
        }
        if state
            .storage
            .has_submitting_deliveries(&ch.room_id, Some(&ch.id))
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
        {
            return Err(AppError::new(
                DomainError::conflict("channel_operation_busy", "频道操作正在进行"),
                rid,
            ));
        }
        if ch.status != ChannelStatus::Archived && !query.close_session {
            let active_sessions = state
                .storage
                .list_active_managed_channel_session_ids(&ch.room_id, &ch.id)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            if !active_sessions.is_empty() {
                return Err(AppError::new(
                    DomainError::conflict(
                        "worktree_remove_requires_close_session",
                        "移除 Git worktree 目录前必须先关闭频道内关联会话",
                    ),
                    rid,
                ));
            }
        }

        let source = room.workspace_path.clone();
        let wt_path = ch.working_path.clone();
        let wt_branch = ch.branch.clone();
        let wt_base_branch = ch.base_branch.clone();
        let wt_base_commit = ch.base_commit.clone();
        let preview = tokio::task::spawn_blocking(move || {
            GitWorktreeDriver::default().preview_removal(
                &source,
                &wt_path,
                wt_branch.as_deref(),
                wt_base_branch.as_deref(),
                wt_base_commit.as_deref(),
            )
        })
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("worktree task failed: {err}")),
                rid.clone(),
            )
        })?;

        validate_worktree_removal_preview(
            &preview,
            ch.branch.as_deref(),
            query.delete_branch,
            query.force_delete_branch,
        )
        .map_err(|e| AppError::new(e, rid.clone()))?;

        should_delete_branch = query.delete_branch && preview.branch_exists && ch.branch.is_some();
        if should_delete_branch && preview.is_branch_merged_or_unchanged {
            safe_verified_tip = preview.branch_tip;
        }
    }

    let session_ids = state
        .storage
        .delete_channel_atomic(
            &ch.room_id,
            &ch.id,
            Utc::now(),
            query.remove_worktree && !query.close_session,
        )
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let failures = if query.close_session && !session_ids.is_empty() {
        close_unreferenced_sessions(&state, &session_ids).await.1
    } else {
        Vec::new()
    };

    if query.remove_worktree {
        if !failures.is_empty() {
            let unknown = failures.iter().any(|f| f.is_unknown);
            let err = if unknown {
                DomainError::unavailable(
                    "channel_delete_partial",
                    "频道已删除，但部分关联会话或 Worktree 资源未能完成清理",
                )
            } else {
                DomainError::conflict(
                    "channel_delete_partial",
                    "频道已删除，但部分关联会话或 Worktree 资源未能完成清理",
                )
            }
            .with_extra("outcome", json!("partial"))
            .with_extra("channelId", json!(ch.id))
            .with_extra(
                "worktreeCleanupFailure",
                json!({
                    "stage": "worktree",
                    "code": "worktree_cleanup_skipped_session_open",
                    "message": "由于部分关联会话未能关闭，已跳过移除 Worktree 目录和分支",
                    "path": ch.working_path,
                    "branch": ch.branch,
                }),
            )
            .with_extra(
                "sessionCloseFailures",
                serialize_session_close_failures(&failures),
            );
            return Err(AppError::new(err, rid));
        }

        let source = room.workspace_path.clone();
        let wt_path = ch.working_path.clone();
        let rm_res = tokio::task::spawn_blocking(move || {
            GitWorktreeDriver::default().remove_worktree(&source, &wt_path)
        })
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("worktree task failed: {err}")),
                rid.clone(),
            )
        })?;
        if let Err(err) = rm_res {
            let unknown = err.code == "worktree_operation_uncertain";
            let partial = if unknown {
                DomainError::unavailable(
                    "channel_delete_partial",
                    "频道已删除，但部分关联会话或 Worktree 资源未能完成清理",
                )
            } else {
                DomainError::conflict(
                    "channel_delete_partial",
                    "频道已删除，但部分关联会话或 Worktree 资源未能完成清理",
                )
            }
            .with_extra("outcome", json!("partial"))
            .with_extra("channelId", json!(ch.id))
            .with_extra(
                "worktreeCleanupFailure",
                json!({
                    "stage": "worktree",
                    "code": err.code,
                    "message": err.message,
                    "path": ch.working_path,
                    "branch": ch.branch,
                }),
            )
            .with_extra("sessionCloseFailures", json!([]));
            return Err(AppError::new(partial, rid));
        }

        if should_delete_branch {
            if let Some(ref br) = ch.branch {
                let source = room.workspace_path.clone();
                let br_owned = br.clone();
                let force = query.force_delete_branch;
                let tip = safe_verified_tip.clone();
                let del_br_res = tokio::task::spawn_blocking(move || {
                    GitWorktreeDriver::default().delete_branch(
                        &source,
                        &br_owned,
                        force,
                        tip.as_deref(),
                    )
                })
                .await
                .map_err(|err| {
                    AppError::new(
                        DomainError::internal(
                            "internal_error",
                            format!("worktree task failed: {err}"),
                        ),
                        rid.clone(),
                    )
                })?;
                if let Err(err) = del_br_res {
                    let unknown = err.code == "worktree_operation_uncertain";
                    let partial = if unknown {
                        DomainError::unavailable(
                            "channel_delete_partial",
                            "频道已删除，但部分关联会话或 Worktree 资源未能完成清理",
                        )
                    } else {
                        DomainError::conflict(
                            "channel_delete_partial",
                            "频道已删除，但部分关联会话或 Worktree 资源未能完成清理",
                        )
                    }
                    .with_extra("outcome", json!("partial"))
                    .with_extra("channelId", json!(ch.id))
                    .with_extra(
                        "worktreeCleanupFailure",
                        json!({
                            "stage": "branch",
                            "code": err.code,
                            "message": err.message,
                            "path": ch.working_path,
                            "branch": ch.branch,
                        }),
                    )
                    .with_extra("sessionCloseFailures", json!([]));
                    return Err(AppError::new(partial, rid));
                }
            }
        }
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    if !failures.is_empty() {
        let unknown = failures.iter().any(|f| f.is_unknown);
        let err = if unknown {
            DomainError::unavailable(
                "channel_delete_partial",
                "频道已删除，但部分关联会话未能确认关闭",
            )
        } else {
            DomainError::conflict(
                "channel_delete_partial",
                "频道已删除，但部分关联会话未能确认关闭",
            )
        }
        .with_extra("outcome", json!("partial"))
        .with_extra("channelId", json!(ch.id))
        .with_extra(
            "sessionCloseFailures",
            serialize_session_close_failures(&failures),
        );
        return Err(AppError::new(err, rid));
    }

    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn archive_channel(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    OptionalJsonBody(body): OptionalJsonBody<ArchiveChannelBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let (requested_name, close_session) = match body {
        Some(parsed) => {
            let name = validate_optional_channel_name_patch(parsed.name)
                .map_err(|e| AppError::new(e, rid.clone()))?;
            (name, parsed.close_session)
        }
        None => (None, true),
    };

    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    fill_channel_working_path(&state, &mut ch).await;

    if ch.is_default {
        return Err(AppError::new(
            DomainError::conflict("default_channel_archive_forbidden", "默认频道不能归档"),
            rid,
        ));
    }

    if ch.status == ChannelStatus::Archived {
        if requested_name.as_deref().is_some_and(|n| n != ch.name) {
            return Err(AppError::new(
                DomainError::conflict("channel_unavailable", "频道已归档"),
                rid,
            ));
        }
        return Ok(Json(ch).into_response());
    }

    if let Some(new_name) = requested_name {
        if new_name != ch.name {
            let active = state
                .storage
                .list_channels(&ch.room_id, Some("active"))
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            if active.iter().any(|c| c.id != ch.id && c.name == new_name) {
                return Err(AppError::new(
                    DomainError::conflict("channel_name_conflict", "频道名称已存在"),
                    rid,
                ));
            }
            ch.name = new_name;
        }
    }

    let session_ids = state
        .storage
        .list_active_managed_channel_session_ids(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    ch.status = ChannelStatus::Archived;
    ch.archived_at = Some(Utc::now());
    state.storage.update_channel(&ch).await.map_err(|e| {
        let mapped = if e.code == "resource_conflict" {
            DomainError::conflict("channel_name_conflict", "频道名称已存在")
        } else {
            e
        };
        AppError::new(mapped, rid.clone())
    })?;
    let _ = state
        .storage
        .append_directory_events(&ch.room_id, &ch.id)
        .await;

    if close_session && !session_ids.is_empty() {
        let (closed, failures) = close_unreferenced_sessions(&state, &session_ids).await;
        if !closed.is_empty() {
            let _ = state
                .storage
                .mark_channel_sessions_offline(&ch.room_id, &ch.id, &closed, Utc::now())
                .await;
        }
        if !failures.is_empty() {
            let unknown = failures.iter().any(|f| f.is_unknown);
            let err = if unknown {
                DomainError::unavailable(
                    "channel_archive_partial",
                    "频道已归档，但部分关联会话未能确认关闭",
                )
            } else {
                DomainError::conflict(
                    "channel_archive_partial",
                    "频道已归档，但部分关联会话未能确认关闭",
                )
            }
            .with_extra("outcome", json!("partial"))
            .with_extra("channelId", json!(ch.id))
            .with_extra("channel", serde_json::to_value(&ch).unwrap_or(json!({})))
            .with_extra(
                "sessionCloseFailures",
                serialize_session_close_failures(&failures),
            );
            return Err(AppError::new(err, rid));
        }
    }

    Ok(Json(ch).into_response())
}

async fn unarchive_channel(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    OptionalJsonBody(body): OptionalJsonBody<UnarchiveBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let requested_name = match body {
        Some(parsed) => validate_optional_channel_name_patch(parsed.name)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        None => None,
    };

    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if ch.workspace_kind == WorkspaceKind::Existing {
        fill_channel_working_path(&state, &mut ch).await;
    }

    if ch.status == ChannelStatus::Archived
        && ch.workspace_kind == WorkspaceKind::Worktree
        && (ch.working_path.trim().is_empty()
            || !tokio::fs::metadata(&ch.working_path)
                .await
                .is_ok_and(|m| m.is_dir()))
    {
        return Err(AppError::new(
            DomainError::conflict("channel_directory_missing", "频道工作目录不存在"),
            rid,
        ));
    }

    if ch.status == ChannelStatus::Active {
        if requested_name.as_deref().is_some_and(|n| n != ch.name) {
            return Err(AppError::new(
                DomainError::conflict("channel_unavailable", "频道已恢复"),
                rid,
            ));
        }
        return Ok(Json(ch).into_response());
    }

    let target_name = requested_name.unwrap_or_else(|| ch.name.clone());
    let active = state
        .storage
        .list_channels(&ch.room_id, Some("active"))
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if active
        .iter()
        .any(|c| c.id != ch.id && c.name == target_name)
    {
        return Err(AppError::new(
            DomainError::conflict("channel_name_conflict", "频道名称已存在"),
            rid,
        ));
    }

    ch.name = target_name;
    ch.status = ChannelStatus::Active;
    ch.archived_at = None;
    state.storage.update_channel(&ch).await.map_err(|e| {
        let mapped = if e.code == "resource_conflict" {
            DomainError::conflict("channel_name_conflict", "频道名称已存在")
        } else {
            e
        };
        AppError::new(mapped, rid)
    })?;
    let _ = state
        .storage
        .append_directory_events(&ch.room_id, &ch.id)
        .await;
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
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if ch.workspace_kind != WorkspaceKind::Worktree {
        return Err(AppError::new(
            DomainError::invalid_input("channel_not_worktree", "该频道不是 Git worktree 频道"),
            rid,
        ));
    }
    let room = state
        .storage
        .get_room(&ch.room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let source = room.workspace_path;
    let wt_path = ch.working_path.clone();
    let wt_branch = ch.branch.clone();
    let wt_base_branch = ch.base_branch.clone();
    let wt_base_commit = ch.base_commit.clone();
    let preview_state = tokio::task::spawn_blocking(move || {
        GitWorktreeDriver::default().preview_removal(
            &source,
            &wt_path,
            wt_branch.as_deref(),
            wt_base_branch.as_deref(),
            wt_base_commit.as_deref(),
        )
    })
    .await
    .map_err(|err| {
        AppError::new(
            DomainError::internal("internal_error", format!("worktree task failed: {err}")),
            rid,
        )
    })?;

    let preview = preview_state.into_preview(
        ch.id,
        ch.working_path,
        ch.branch,
        ch.base_branch,
        ch.base_commit,
    );
    Ok(Json(preview).into_response())
}

async fn channel_clear(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    fill_channel_working_path(&state, &mut ch).await;

    let active_members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let bindings: Vec<(String, String)> = active_members
        .into_iter()
        .filter(|m| {
            m.kind == MemberKind::Agent
                && m.hosting_mode != conflua_domain::models::HostingMode::External
        })
        .filter_map(|m| {
            m.session_id
                .filter(|s| !s.trim().is_empty())
                .map(|sid| (m.id, sid))
        })
        .collect();
    let retire_member_ids: Vec<String> = if bindings.is_empty() {
        Vec::new()
    } else {
        let mut seen = std::collections::HashSet::new();
        let session_ids: Vec<String> = bindings
            .iter()
            .filter(|(_, sid)| seen.insert(sid.clone()))
            .map(|(_, sid)| sid.clone())
            .collect();
        let reachable = state
            .runtime_adapter
            .connected_sessions(&session_ids)
            .await
            .map_err(|_| {
                AppError::new(
                    DomainError::unavailable(
                        "session_metadata_unavailable",
                        "无法核验成员连接状态，请刷新后重试",
                    ),
                    rid.clone(),
                )
            })?;
        bindings
            .into_iter()
            .filter(|(_, sid)| !reachable.contains(sid))
            .map(|(mid, _)| mid)
            .collect()
    };

    let cleared = state
        .storage
        .clear_channel_atomic(&ch.room_id, &ch.id, Utc::now(), &retire_member_ids)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let metadata = build_metadata_object(&state, &ch)
        .await
        .map_err(|e| AppError::new(e, rid))?;

    Ok(Json(json!({
        "removedMessages": cleared.removed_messages,
        "removedMembers": cleared.removed_members,
        "metadata": Value::Object(metadata),
    }))
    .into_response())
}

async fn build_activity_fields(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<(serde_json::Value, i64), DomainError> {
    let (statuses, total, event_id) = tokio::try_join!(
        state.storage.delivery_status_counts(room_id, channel_id),
        state.storage.count_messages(room_id, channel_id),
        state.storage.latest_event_id(room_id, channel_id),
    )?;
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
    let (mut room, (summary, event_id), mut groups, members, sessions, active_channels) = tokio::try_join!(
        state.storage.get_room(&ch.room_id),
        build_activity_fields(state, &ch.room_id, &ch.id),
        state.storage.list_member_groups(&ch.room_id, &ch.id),
        state.storage.list_members(&ch.room_id, &ch.id, true),
        state.storage.list_channel_sessions(&ch.room_id, &ch.id),
        state.storage.list_channels(&ch.room_id, Some("active")),
    )?;
    state.attach_room_repository_key_async(&mut room).await;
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
    let mut joined_by_session: std::collections::HashMap<String, Vec<serde_json::Value>> =
        std::collections::HashMap::new();
    for channel in &active_channels {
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
            if member.kind != MemberKind::Agent {
                continue;
            }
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
    QueryParams(raw_query): QueryParams<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;
    let query = parse_snapshot_query(&raw_query).map_err(|e| AppError::new(e, rid.clone()))?;
    let mut ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    fill_channel_working_path(&state, &mut ch).await;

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

    let mut map = build_metadata_object(&state, &ch)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let filter = MessageFilter {
        member_id: query.member_id,
        keyword: query.keyword,
        before_seq: query.before_seq,
        after_seq: query.after_seq,
        limit: query.limit,
        ..Default::default()
    };
    let mut page = if let Some(around_seq) = query.around_seq {
        state
            .storage
            .select_around_message_window(&ch.room_id, &ch.id, around_seq, &filter)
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

    map.insert(
        "messages".into(),
        serde_json::to_value(&page.messages).unwrap_or(json!([])),
    );
    map.insert("hasMore".into(), json!(page.has_more));
    map.insert("nextBeforeSeq".into(), json!(next_before_seq));
    map.insert("hasNewer".into(), json!(page.has_newer));
    map.insert("nextAfterSeq".into(), json!(next_after_seq));
    map.insert("channelId".into(), json!(ch.id));
    map.insert("workingPath".into(), json!(ch.working_path));
    map.insert("status".into(), json!(ch.status));
    map.insert("archivedAt".into(), json!(ch.archived_at));

    Ok(Json(serde_json::Value::Object(map)).into_response())
}

async fn channel_metadata(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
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
    let map = build_metadata_object(&state, &ch)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(serde_json::Value::Object(map)).into_response())
}

async fn channel_activity(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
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
        .list_room_events_after(room_id, channel_id, after_event_id, limit + 1)
        .await?;
    let has_more = rows.len() > limit as usize;
    if has_more {
        rows.truncate(limit as usize);
    }
    let next_event_id = rows.last().map(|e| e.event_id).unwrap_or(after_event_id);
    let events: Vec<Value> = rows
        .iter()
        .map(|e| {
            json!({
                "eventId": e.event_id,
                "kind": e.kind,
                "entityId": e.entity_id,
                "messageId": e.message_id,
            })
        })
        .collect();
    let payload = json!({
        "events": events,
        "nextEventId": next_event_id,
        "hasMore": has_more,
        "resyncRequired": false,
    });
    Ok((payload, next_event_id, has_more, false))
}

async fn channel_events(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    QueryParams(query): QueryParams<EventsQuery>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if query.after_event_id < 0 || !(1..=200).contains(&query.limit) {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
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
    QueryParams(query): QueryParams<EventsQuery>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if query.after_event_id < 0 || !(1..=200).contains(&query.limit) {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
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
        .map_err(|e| AppError::new(e, rid))?;
    let room_id = ch.room_id;
    let ch_id = ch.id;
    let initial_after = query.after_event_id;
    let limit = query.limit;
    Ok(ws
        .on_upgrade(move |socket| {
            run_channel_event_stream(socket, state, room_id, ch_id, initial_after, limit)
        })
        .into_response())
}

const EVENT_STREAM_KEEPALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3);

async fn run_channel_event_stream(
    socket: WebSocket,
    state: AppState,
    room_id: String,
    channel_id: String,
    after_event_id: i64,
    limit: i64,
) {
    run_channel_event_stream_with_keepalive(
        socket,
        state,
        room_id,
        channel_id,
        after_event_id,
        limit,
        EVENT_STREAM_KEEPALIVE_INTERVAL,
    )
    .await;
}

async fn run_channel_event_stream_with_keepalive(
    mut socket: WebSocket,
    state: AppState,
    room_id: String,
    channel_id: String,
    mut after_event_id: i64,
    limit: i64,
    keepalive_interval: std::time::Duration,
) {
    // Subscribe BEFORE the initial query so events committed during the first fetch are never lost.
    let mut rx = state.storage.subscribe_channel_events();
    let is_sqlite = state.storage.is_sqlite();
    let mut need_query = true;

    loop {
        let has_more = if need_query {
            let (payload, next_event_id, has_more, resync_required) =
                match fetch_channel_events_page(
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
                        let _ = socket
                            .send(WsMessage::Close(Some(CloseFrame {
                                code: 1011,
                                reason: "Internal error".into(),
                            })))
                            .await;
                        return;
                    }
                };
            let Ok(text) = serde_json::to_string(&payload) else {
                let _ = socket
                    .send(WsMessage::Close(Some(CloseFrame {
                        code: 1011,
                        reason: "Internal error".into(),
                    })))
                    .await;
                return;
            };
            if socket.send(WsMessage::Text(text.into())).await.is_err() {
                return;
            }
            if resync_required {
                let _ = socket
                    .send(WsMessage::Close(Some(CloseFrame {
                        code: 1000,
                        reason: "".into(),
                    })))
                    .await;
                return;
            }
            after_event_id = next_event_id;
            has_more
        } else {
            // SQLite single-writer idle keepalive: lightweight empty frame with zero DB query.
            let heartbeat = json!({
                "events": [],
                "nextEventId": after_event_id,
                "hasMore": false,
                "resyncRequired": false,
            });
            let Ok(text) = serde_json::to_string(&heartbeat) else {
                return;
            };
            if socket.send(WsMessage::Text(text.into())).await.is_err() {
                return;
            }
            false
        };

        if has_more {
            need_query = true;
            continue;
        }

        // Fixed keepalive deadline ensures unrelated channel notifications or pings never starve keepalive.
        let deadline = tokio::time::Instant::now() + keepalive_interval;
        let sleep = tokio::time::sleep_until(deadline);
        tokio::pin!(sleep);
        let mut rx_closed = false;
        need_query = loop {
            tokio::select! {
                recv_res = rx.recv(), if !rx_closed => {
                    match recv_res {
                        Ok(notified_channel) if notified_channel == channel_id => {
                            // Coalesce burst notifications already queued so we fetch once.
                            for _ in 0..64 {
                                match rx.try_recv() {
                                    Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
                                    Err(
                                        tokio::sync::broadcast::error::TryRecvError::Empty
                                        | tokio::sync::broadcast::error::TryRecvError::Closed,
                                    ) => break,
                                }
                            }
                            break true;
                        }
                        Ok(_) => {
                            // Unrelated channel event: ignore without resetting keepalive deadline.
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            break true;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            rx_closed = true;
                        }
                    }
                }
                ws_msg = socket.recv() => {
                    match ws_msg {
                        Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => return,
                        Some(Ok(WsMessage::Ping(bytes))) => {
                            if socket.send(WsMessage::Pong(bytes)).await.is_err() {
                                return;
                            }
                        }
                        Some(Ok(_)) => {}
                    }
                }
                () = &mut sleep => {
                    // 3s keepalive expired:
                    // - SQLite: send empty heartbeat frame (zero DB query)
                    // - PostgreSQL: run fallback DB query to pick up cross-process writes
                    break !is_sqlite;
                }
            }
        };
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
    let read_cursors = state.read_cursors.clone();
    let attached = tokio::task::spawn_blocking(move || read_cursors.attach_seen_seqs(&rows))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("read cursors task failed: {err}")),
                rid.clone(),
            )
        })?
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
    let read_cursors = state.read_cursors.clone();
    let updated = tokio::task::spawn_blocking(move || read_cursors.update(body))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal(
                    "internal_error",
                    format!("read cursors update task failed: {err}"),
                ),
                rid.clone(),
            )
        })?
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(updated).into_response())
}

const VALID_SKILL_RUNTIMES: &[&str] = &["codex", "antigravity", "grok", "claude"];

fn parse_skills_query(raw_qs: Option<&str>) -> Result<(Option<Vec<String>>, bool), DomainError> {
    let mut explicit_runtimes: Option<Vec<String>> = None;
    let mut force_reload = false;
    for (k, v) in url::form_urlencoded::parse(raw_qs.unwrap_or("").as_bytes()) {
        let key = k.as_ref();
        let val = v.into_owned();
        if val.contains('\0') {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        match key {
            "runtime" => {
                if !VALID_SKILL_RUNTIMES.contains(&val.as_str()) {
                    return Err(DomainError::invalid_input(
                        "validation_error",
                        format!("Unsupported runtime: {val}"),
                    ));
                }
                let list = explicit_runtimes.get_or_insert_with(Vec::new);
                if !list.contains(&val) {
                    list.push(val);
                }
            }
            "force_reload" => {
                force_reload = match val.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" | "on" => true,
                    "false" | "0" | "no" | "off" => false,
                    _ => {
                        return Err(DomainError::invalid_input(
                            "validation_error",
                            "Validation error",
                        ));
                    }
                };
            }
            _ => {}
        }
    }
    Ok((explicit_runtimes, force_reload))
}

async fn channel_skills(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    RawQuery(raw_qs): RawQuery,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let (explicit_runtimes, force_reload) =
        parse_skills_query(raw_qs.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut cwd = ch.working_path;
    if ch.workspace_kind == WorkspaceKind::Worktree {
        if cwd.trim().is_empty() || !tokio::fs::metadata(&cwd).await.is_ok_and(|m| m.is_dir()) {
            return Err(AppError::new(
                DomainError::conflict("channel_directory_missing", "频道工作目录不存在"),
                rid,
            ));
        }
    } else if cwd.is_empty() {
        if let Ok(room) = state.storage.get_room(&ch.room_id).await {
            cwd = room.workspace_path;
        }
    }

    let target_runtimes = match explicit_runtimes {
        Some(list) => list,
        None => {
            let members = state
                .storage
                .list_members(&ch.room_id, &ch.id, false)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            let bound_sids: Vec<String> = members
                .into_iter()
                .filter(|m| m.kind == MemberKind::Agent)
                .filter_map(|m| m.session_id)
                .collect();
            if bound_sids.is_empty() {
                Vec::new()
            } else {
                let sessions = state
                    .storage
                    .list_channel_sessions(&ch.room_id, &ch.id)
                    .await
                    .map_err(|e| AppError::new(e, rid.clone()))?;
                let by_id: std::collections::HashMap<String, String> =
                    sessions.into_iter().map(|s| (s.id, s.runtime)).collect();
                let mut resolved: std::collections::BTreeSet<String> =
                    std::collections::BTreeSet::new();
                for sid in bound_sids {
                    let candidate = by_id
                        .get(&sid)
                        .filter(|rt| VALID_SKILL_RUNTIMES.contains(&rt.as_str()))
                        .cloned()
                        .or_else(|| {
                            state
                                .runtime_adapter
                                .resolve_session_runtime(&sid)
                                .filter(|rt| VALID_SKILL_RUNTIMES.contains(&rt.as_str()))
                        })
                        .unwrap_or_else(|| "codex".to_string());
                    resolved.insert(candidate);
                }
                resolved.into_iter().collect()
            }
        }
    };

    let payload = state
        .runtime_adapter
        .list_channel_skills_for_runtimes(&cwd, &target_runtimes, force_reload)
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
                    reasoning_effort: None,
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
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

    #[derive(Default)]
    struct MockSessionCloseAdapter {
        closed: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        fail_session: std::sync::Arc<std::sync::Mutex<Option<(String, DomainError)>>>,
    }

    impl crate::ports::RuntimeAdapterPort for MockSessionCloseAdapter {
        fn list_models<'a>(
            &'a self,
            _runtime: &'a str,
            _session_id: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "models": [] })) })
        }

        fn list_sessions<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }

        fn create_session<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
            _model: Option<&'a str>,
            _effort: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }

        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            _cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            Box::pin(async move { Ok(json!({ "sessionId": sid })) })
        }

        fn interrupt_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            Box::pin(async move { Ok(json!({ "sessionId": sid })) })
        }

        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            let closed = self.closed.clone();
            let fail = self.fail_session.clone();
            Box::pin(async move {
                if let Some((target, err)) = fail.lock().unwrap().clone() {
                    if target == sid {
                        return Err(err);
                    }
                }
                closed.lock().unwrap().push(sid.clone());
                Ok(json!({ "sessionId": sid, "status": "closed" }))
            })
        }

        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            _model: Option<&'a str>,
            _reasoning_effort: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            Box::pin(async move { Ok(json!({ "sessionId": sid })) })
        }

        fn list_member_mcp<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "servers": [] })) })
        }

        fn list_channel_skills<'a>(
            &'a self,
            _cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "skills": [], "errors": [] })) })
        }

        fn apply_codex_proxy<'a>(&'a self) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn run_git(cwd: &std::path::Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("git must execute");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn init_git_repo(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).unwrap();
        run_git(dir, &["init", "-b", "main"]);
        run_git(dir, &["config", "user.email", "test@example.com"]);
        run_git(dir, &["config", "user.name", "Tester"]);
        std::fs::write(dir.join("README.md"), "hello\n").unwrap();
        run_git(dir, &["add", "."]);
        run_git(dir, &["commit", "-m", "initial"]);
    }

    #[tokio::test]
    async fn worktree_http_lifecycle_unarchive_and_clear_end_to_end() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("http-wt.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let adapter = std::sync::Arc::new(MockSessionCloseAdapter::default());
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let state = AppState::new(cfg, storage.clone())
            .unwrap()
            .with_runtime_adapter(adapter.clone());
        let app = build_app(state);

        let repo = dir.path().join("repo");
        init_git_repo(&repo);
        run_git(&repo, &["branch", "release/v1"]);

        // Create room at repo root
        let room_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/room")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "RepoRoom", "workspacePath": repo.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(room_resp.status(), StatusCode::CREATED);
        let room = read_json(room_resp).await;
        let room_id = room["id"].as_str().unwrap().to_string();

        // 1. GET /api/room/{id}/worktree-context
        let ctx_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/room/{room_id}/worktree-context"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ctx_resp.status(), StatusCode::OK);
        let ctx = read_json(ctx_resp).await;
        assert_eq!(ctx["isGitRepo"], true);
        assert_eq!(ctx["isRepositoryRoot"], true);
        assert_eq!(ctx["currentBranch"], "main");
        assert!(ctx["headCommit"].as_str().is_some_and(|s| s.len() == 40));
        assert!(ctx["headShortCommit"].as_str().is_some());
        assert!(ctx["branches"]
            .as_array()
            .unwrap()
            .contains(&json!("release/v1")));
        assert!(ctx["errorCode"].is_null());

        // 2. Reject worktreeName/baseBranch when useWorktree=false
        let bad_name = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/room/{room_id}/channel"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "plain", "useWorktree": false, "worktreeName": "wt1"})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_name.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            read_json(bad_name).await["code"],
            "worktree_name_requires_worktree"
        );

        let bad_base = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/room/{room_id}/channel"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "plain", "useWorktree": false, "baseBranch": "main"})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_base.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            read_json(bad_base).await["code"],
            "worktree_base_branch_requires_worktree"
        );

        // 3. Reject missing baseBranch with 422 worktree_base_branch_not_found
        let missing_base = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/room/{room_id}/channel"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "bad-wt",
                            "useWorktree": true,
                            "worktreeName": "bad-wt",
                            "baseBranch": "does-not-exist"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_base.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            read_json(missing_base).await["code"],
            "worktree_base_branch_not_found"
        );

        // 4. Create valid worktree channel
        let wt_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/room/{room_id}/channel"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "Feature WT",
                            "useWorktree": true,
                            "worktreeName": "feat1",
                            "baseBranch": "release/v1"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wt_resp.status(), StatusCode::CREATED);
        let wt_ch = read_json(wt_resp).await;
        let wt_ch_id = wt_ch["id"].as_str().unwrap().to_string();
        let wt_path = wt_ch["workingPath"].as_str().unwrap().to_string();
        assert_eq!(wt_ch["workspaceKind"], "worktree");
        assert_eq!(wt_ch["branch"], "conflua/feat1");
        assert_eq!(wt_ch["baseBranch"], "release/v1");
        assert!(wt_ch["baseCommit"].as_str().is_some_and(|s| s.len() == 40));
        assert!(std::path::Path::new(&wt_path).is_dir());

        // 5. Non-worktree channel preview returns 422 channel_not_worktree
        let default_ch = storage
            .list_channels(&room_id, Some("active"))
            .await
            .unwrap()
            .into_iter()
            .find(|c| c.is_default)
            .unwrap();
        let non_wt_prev = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/channel/{}/worktree-removal-preview",
                        default_ch.id
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(non_wt_prev.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(read_json(non_wt_prev).await["code"], "channel_not_worktree");

        // 6. Bind two sessions: one exclusive to wt_ch, one shared with default_ch
        let now = Utc::now();
        for sid in ["sess-only", "sess-shared"] {
            storage
                .upsert_session(
                    &room_id,
                    &Session {
                        id: sid.into(),
                        name: sid.into(),
                        provider: "codex".into(),
                        runtime: "codex".into(),
                        model: None,
                        reasoning_effort: None,
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: true,
                    },
                )
                .await
                .unwrap();
        }
        storage
            .insert_member(
                &room_id,
                &wt_ch_id,
                &Member {
                    id: "ag-only".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-only".into()),
                    group_id: None,
                    name: "Only".into(),
                    initials: "O".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        for (cid, mid) in [(&wt_ch_id, "ag-shared-1"), (&default_ch.id, "ag-shared-2")] {
            storage
                .insert_member(
                    &room_id,
                    cid,
                    &Member {
                        id: mid.into(),
                        kind: MemberKind::Agent,
                        session_id: Some("sess-shared".into()),
                        group_id: None,
                        name: "Shared".into(),
                        initials: "S".into(),
                        presence: Presence::Available,
                        activity: String::new(),
                        activity_source: "codex".into(),
                        observed_at: Some(now),
                        deleted_at: None,
                        hosting_mode: conflua_domain::models::HostingMode::Managed,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
        }

        // 7. Archive wt_ch with close_session=true -> closes sess-only, does NOT close sess-shared
        let arch_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{wt_ch_id}/archive"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"closeSession": true}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(arch_resp.status(), StatusCode::OK);
        assert_eq!(
            adapter.closed.lock().unwrap().as_slice(),
            &["sess-only".to_string()]
        );

        // 8. Unarchive name conflict detection & rename
        let dup_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/room/{room_id}/channel"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Feature WT", "useWorktree": false}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup_resp.status(), StatusCode::CREATED);

        let unarch_conflict = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{wt_ch_id}/unarchive"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unarch_conflict.status(), StatusCode::CONFLICT);
        assert_eq!(
            read_json(unarch_conflict).await["code"],
            "channel_name_conflict"
        );

        let unarch_ok = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{wt_ch_id}/unarchive"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Feature WT Restored"}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unarch_ok.status(), StatusCode::OK);
        assert_eq!(read_json(unarch_ok).await["name"], "Feature WT Restored");

        // 9. Channel clear actually clears messages & triggers clear resync event
        let mut msg = Message {
            id: "m-clear-1".into(),
            publication_id: None,
            seq: 0,
            sender_id: "ag-only".into(),
            sender_name: "Only".into(),
            content: "clear me".into(),
            capabilities: vec![],
            mentioned_member_ids: vec![],
            mentioned_group_ids: vec![],
            group_mentions: vec![],
            recipient_ids: vec![],
            reply_to_message_id: None,
            created_at: now,
            deliveries: vec![],
        };
        storage
            .publish_message_atomic(&room_id, &wt_ch_id, &mut msg)
            .await
            .unwrap();
        let ev_before = storage.latest_event_id(&room_id, &wt_ch_id).await.unwrap();

        let clear_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{wt_ch_id}/clear"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(clear_resp.status(), StatusCode::OK);
        let clear_body = read_json(clear_resp).await;
        assert_eq!(clear_body["removedMessages"], 1);
        assert_eq!(clear_body["removedMembers"], 0);
        assert_eq!(clear_body["metadata"]["summary"]["totalMessages"], 0);

        let ev_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/channel/{wt_ch_id}/event?after_event_id={ev_before}"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(read_json(ev_resp).await["resyncRequired"], true);

        // 10. Dirty worktree blocks delete_channel with remove_worktree=true
        std::fs::write(std::path::Path::new(&wt_path).join("dirty.txt"), "wip").unwrap();
        let dirty_del = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!(
                        "/api/channel/{wt_ch_id}?remove_worktree=true&delete_branch=true"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dirty_del.status(), StatusCode::CONFLICT);
        assert_eq!(read_json(dirty_del).await["code"], "worktree_dirty");

        // Commit file -> unmerged blocks without force_delete_branch=true, succeeds with force=true
        run_git(std::path::Path::new(&wt_path), &["add", "dirty.txt"]);
        run_git(
            std::path::Path::new(&wt_path),
            &["commit", "-m", "unmerged"],
        );
        let unmerged_del = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!(
                        "/api/channel/{wt_ch_id}?remove_worktree=true&delete_branch=true"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unmerged_del.status(), StatusCode::CONFLICT);
        assert_eq!(
            read_json(unmerged_del).await["code"],
            "worktree_branch_unmerged"
        );

        let ok_del = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!(
                        "/api/channel/{wt_ch_id}?remove_worktree=true&delete_branch=true&force_delete_branch=true"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_del.status(), StatusCode::NO_CONTENT);
        assert!(!std::path::Path::new(&wt_path).exists());

        // 11. Delete room closes sess-shared now that no other room references it
        adapter.closed.lock().unwrap().clear();
        let del_room = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/room/{room_id}?close_session=true"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_room.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            adapter.closed.lock().unwrap().as_slice(),
            &["sess-shared".to_string()]
        );

        storage.pool().close().await;
    }

    #[tokio::test]
    async fn unarchive_worktree_channel_rejects_missing_directory_and_partial_errors_work() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("http-wt-missing.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let adapter = std::sync::Arc::new(MockSessionCloseAdapter::default());
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let state = AppState::new(cfg, storage.clone())
            .unwrap()
            .with_runtime_adapter(adapter.clone());
        let app = build_app(state);

        let repo = dir.path().join("repo2");
        init_git_repo(&repo);
        let room_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/room")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "R2", "workspacePath": repo.to_string_lossy()}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let room_id = read_json(room_resp).await["id"]
            .as_str()
            .unwrap()
            .to_string();

        let wt_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/room/{room_id}/channel"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "WT2", "useWorktree": true, "worktreeName": "wt2"})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wt_resp.status(), StatusCode::CREATED);
        let wt_ch = read_json(wt_resp).await;
        let wt_ch_id = wt_ch["id"].as_str().unwrap().to_string();
        let wt_path = wt_ch["workingPath"].as_str().unwrap().to_string();

        // Bind a session whose close will fail -> archive returns 409 channel_archive_partial
        let now = Utc::now();
        storage
            .upsert_session(
                &room_id,
                &Session {
                    id: "sess-fail".into(),
                    name: "fail".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                &room_id,
                &wt_ch_id,
                &Member {
                    id: "ag-fail".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-fail".into()),
                    group_id: None,
                    name: "Fail".into(),
                    initials: "F".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        *adapter.fail_session.lock().unwrap() = Some((
            "sess-fail".to_string(),
            DomainError::conflict("session_close_rejected", "close rejected"),
        ));

        let partial = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{wt_ch_id}/archive"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"closeSession": true}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(partial.status(), StatusCode::CONFLICT);
        let partial_body = read_json(partial).await;
        assert_eq!(partial_body["code"], "channel_archive_partial");
        assert_eq!(partial_body["outcome"], "partial");
        assert_eq!(partial_body["channelId"], wt_ch_id);
        assert_eq!(
            partial_body["sessionCloseFailures"][0]["sessionId"],
            "sess-fail"
        );

        // Remove worktree dir on disk -> unarchive must reject with 409 channel_directory_missing
        std::fs::remove_dir_all(&wt_path).unwrap();
        let missing_unarch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{wt_ch_id}/unarchive"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_unarch.status(), StatusCode::CONFLICT);
        assert_eq!(
            read_json(missing_unarch).await["code"],
            "channel_directory_missing"
        );

        storage.pool().close().await;
    }

    #[tokio::test]
    async fn update_room_rejects_relative_and_conflicting_workspace_paths() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("room_patch.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let state = AppState::new(cfg, storage.clone()).unwrap();
        let app = build_app(state);

        let repo_a = dir.path().join("repo-a");
        init_git_repo(&repo_a);
        let dir_b = dir.path().join("dir-b");
        let dir_c = dir.path().join("dir-c");
        std::fs::create_dir_all(&dir_b).unwrap();
        std::fs::create_dir_all(&dir_c).unwrap();

        let room_a_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/room")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Room A", "workspacePath": repo_a.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(room_a_resp.status(), StatusCode::CREATED);
        let room_a = read_json(room_a_resp).await;
        let room_a_id = room_a["id"].as_str().unwrap().to_string();

        let wt_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/room/{room_a_id}/channel"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "WT", "useWorktree": true, "worktreeName": "wt-conflict"})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wt_resp.status(), StatusCode::CREATED);
        let wt_path = read_json(wt_resp).await["workingPath"]
            .as_str()
            .unwrap()
            .to_string();

        let room_b_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/room")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Room B", "workspacePath": dir_b.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(room_b_resp.status(), StatusCode::CREATED);
        let room_b_id = read_json(room_b_resp).await["id"]
            .as_str()
            .unwrap()
            .to_string();

        // 1. Relative workspacePath -> 422 workspace_path_not_absolute
        let rel = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/room/{room_b_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Room B", "workspacePath": "relative/path"}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rel.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(read_json(rel).await["code"], "workspace_path_not_absolute");

        // 2. Collides with Room A -> 409 workspace_room_exists
        let collide_room = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/room/{room_b_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Room B", "workspacePath": repo_a.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(collide_room.status(), StatusCode::CONFLICT);
        assert_eq!(
            read_json(collide_room).await["code"],
            "workspace_room_exists"
        );

        // 3. Collides with Room A's worktree channel path -> 409 workspace_room_exists
        let collide_wt = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/room/{room_b_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Room B", "workspacePath": wt_path}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(collide_wt.status(), StatusCode::CONFLICT);
        assert_eq!(read_json(collide_wt).await["code"], "workspace_room_exists");

        // 4. Own current path or new unused absolute path -> 200 OK
        let ok_same = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/room/{room_b_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Room B Renamed", "workspacePath": dir_b.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_same.status(), StatusCode::OK);

        let ok_new = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/room/{room_b_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Room B Moved", "workspacePath": dir_c.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_new.status(), StatusCode::OK);
        let moved = read_json(ok_new).await;
        assert_eq!(moved["name"], "Room B Moved");
        assert!(moved["workspacePath"].as_str().unwrap().ends_with("dir-c"));

        storage.pool().close().await;
    }

    #[tokio::test]
    async fn repository_key_and_multi_runtime_channel_skills_contracts_work_end_to_end() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("phase4_http.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let prefs = std::sync::Arc::new(conflua_storage::PreferencesStore::new(
            dir.path().join("preferences.json"),
        ));
        let manager = std::sync::Arc::new(conflua_runtimes::manager::RuntimeManager::new(
            conflua_runtimes::manager::RuntimeManagerConfig::new(
                "http://127.0.0.1:0",
                dir.path().to_path_buf(),
            ),
            std::sync::Arc::new(move || prefs.load().unwrap_or_default()),
        ));
        let live_adapter =
            std::sync::Arc::new(crate::runtime_adapter::LiveRuntimeAdapter::new(manager));
        let state = AppState::new(cfg, storage.clone())
            .unwrap()
            .with_runtime_adapter(live_adapter);
        let app = build_app(state);

        let repo = dir.path().join("repo-shuttle");
        init_git_repo(&repo);
        let status = std::process::Command::new("git")
            .current_dir(&repo)
            .args([
                "remote",
                "add",
                "origin",
                "git@GitHub.com:LeonineW/Conflua.git",
            ])
            .status()
            .unwrap();
        assert!(status.success());

        for (rel, name) in [
            (".agents/skills", "shared-skill"),
            (".claude/skills", "claude-only"),
            (".codex/skills", "codex-only"),
        ] {
            let sdir = repo.join(rel).join(name);
            std::fs::create_dir_all(&sdir).unwrap();
            std::fs::write(
                sdir.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: {name} desc\n---\nbody\n"),
            )
            .unwrap();
        }

        let created_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/room")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Shuttle", "workspacePath": repo.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(created_resp.status(), StatusCode::CREATED);
        let created_room = read_json(created_resp).await;
        assert_eq!(created_room["repositoryKey"], "github.com/leoninew/conflua");
        let room_id = created_room["id"].as_str().unwrap().to_string();

        let rooms_json = read_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri("/api/room")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(
            rooms_json[0]["repositoryKey"],
            "github.com/leoninew/conflua"
        );

        let ch_list = read_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri(format!("/api/room/{room_id}/channel"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let ch_id = ch_list["channels"][0]["id"].as_str().unwrap().to_string();

        let meta = read_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri(format!("/api/channel/{ch_id}/metadata"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(meta["room"]["repositoryKey"], "github.com/leoninew/conflua");

        let snap = read_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri(format!("/api/channel/{ch_id}/snapshot"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(snap["room"]["repositoryKey"], "github.com/leoninew/conflua");

        // Multi-runtime skills intersection & validation
        let bad_rt = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/channel/{ch_id}/skills?runtime=unknown"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_rt.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let bad_bool = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/channel/{ch_id}/skills?force_reload=maybe"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_bool.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let claude_only = read_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri(format!(
                            "/api/channel/{ch_id}/skills?runtime=claude&force_reload=true"
                        ))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let claude_names: Vec<&str> = claude_only["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["name"].as_str())
            .collect();
        assert!(claude_names.contains(&"shared-skill"));
        assert!(claude_names.contains(&"claude-only"));
        assert!(!claude_names.contains(&"codex-only"));

        let intersected = read_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri(format!(
                            "/api/channel/{ch_id}/skills?runtime=claude&runtime=codex"
                        ))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let inter_names: Vec<&str> = intersected["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["name"].as_str())
            .collect();
        assert!(inter_names.contains(&"shared-skill"));
        assert!(!inter_names.contains(&"claude-only"));
        assert!(!inter_names.contains(&"codex-only"));

        storage.pool().close().await;
    }

    #[derive(Default)]
    struct MockClearAndSkillsAdapter {
        reachable: std::sync::Arc<std::sync::Mutex<Option<std::collections::HashSet<String>>>>,
        runtime_hints: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
        captured_runtimes: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        captured_force_reload: std::sync::Arc<std::sync::Mutex<bool>>,
    }

    impl crate::ports::RuntimeAdapterPort for MockClearAndSkillsAdapter {
        fn list_models<'a>(
            &'a self,
            _runtime: &'a str,
            _session_id: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "models": [] })) })
        }

        fn list_sessions<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!([])) })
        }

        fn connected_sessions<'a>(
            &'a self,
            _session_ids: &'a [String],
        ) -> crate::ports::BoxFuture<'a, Result<std::collections::HashSet<String>, DomainError>>
        {
            let guard = self.reachable.lock().unwrap().clone();
            Box::pin(async move {
                match guard {
                    Some(set) => Ok(set),
                    None => Err(DomainError::unavailable("boom", "runtime down")),
                }
            })
        }

        fn resolve_session_runtime(&self, session_id: &str) -> Option<String> {
            self.runtime_hints.lock().unwrap().get(session_id).cloned()
        }

        fn create_session<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
            _model: Option<&'a str>,
            _effort: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({})) })
        }

        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            _cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            Box::pin(async move { Ok(json!({ "sessionId": sid })) })
        }

        fn interrupt_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            Box::pin(async move { Ok(json!({ "sessionId": sid })) })
        }

        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
        }

        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            _model: Option<&'a str>,
            _reasoning_effort: Option<&'a str>,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            Box::pin(async move { Ok(json!({ "sessionId": sid })) })
        }

        fn list_member_mcp<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "servers": [] })) })
        }

        fn list_channel_skills<'a>(
            &'a self,
            _cwd: &'a str,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async { Ok(json!({ "skills": [], "errors": [] })) })
        }

        fn list_channel_skills_for_runtimes<'a>(
            &'a self,
            _cwd: &'a str,
            runtimes: &'a [String],
            force_reload: bool,
        ) -> crate::ports::BoxFuture<'a, Result<Value, DomainError>> {
            *self.captured_runtimes.lock().unwrap() = runtimes.to_vec();
            *self.captured_force_reload.lock().unwrap() = force_reload;
            Box::pin(async { Ok(json!({ "skills": [], "errors": [] })) })
        }

        fn apply_codex_proxy<'a>(&'a self) -> crate::ports::BoxFuture<'a, Result<(), DomainError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn wave2_rooms_channels_contract_parity_p0_p1_p2() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("wave2-rooms.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let adapter = std::sync::Arc::new(MockClearAndSkillsAdapter::default());
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let state = AppState::new(cfg, storage.clone())
            .unwrap()
            .with_runtime_adapter(adapter.clone());
        let app = build_app(state);

        // P0-1: POST /api/room rejects relative path, accepts snake_case, returns 409 workspace_room_exists
        let rel_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/room")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Rel", "workspacePath": "rel/path"}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rel_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            read_json(rel_resp).await["code"],
            "workspace_path_not_absolute"
        );

        let ws_dir = dir.path().join("ws-main");
        std::fs::create_dir_all(&ws_dir).unwrap();
        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/room")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Main", "workspace_path": ws_dir.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::CREATED);
        let room_json = read_json(created).await;
        assert_eq!(room_json["description"], "");
        assert!(room_json.as_object().unwrap().contains_key("repositoryKey"));
        assert!(room_json["repositoryKey"].is_null());
        let room_id = room_json["id"].as_str().unwrap().to_string();

        let dup = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/room")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"name": "Dup", "workspacePath": ws_dir.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup.status(), StatusCode::CONFLICT);
        assert_eq!(read_json(dup).await["code"], "workspace_room_exists");

        let ch_list = read_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/room/{room_id}/channel"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let default_ch_id = ch_list["channels"][0]["id"].as_str().unwrap().to_string();

        // P0-2 & P2-1: 205 events -> limit=200 hasMore=true and exact 4-key RoomEvent projection
        for idx in 0..205 {
            storage
                .append_room_event(
                    &room_id,
                    &default_ch_id,
                    "message",
                    &format!("e{idx}"),
                    None,
                )
                .await
                .unwrap();
        }
        let ev_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/channel/{default_ch_id}/event?after_event_id=0&limit=200"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ev_resp.status(), StatusCode::OK);
        let ev_page = read_json(ev_resp).await;
        assert_eq!(ev_page["events"].as_array().unwrap().len(), 200);
        assert_eq!(ev_page["hasMore"], true);
        let first_ev_obj = ev_page["events"][0].as_object().unwrap();
        assert_eq!(first_ev_obj.len(), 4);
        assert!(first_ev_obj.contains_key("eventId"));
        assert!(first_ev_obj.contains_key("kind"));
        assert!(first_ev_obj.contains_key("entityId"));
        assert!(first_ev_obj.contains_key("messageId"));

        // P1-7: Invalid query params return 422 JSON validation_error
        for uri in [
            format!("/api/room/{room_id}/channel?status=bogus"),
            format!("/api/room/{room_id}/channel?limit=0"),
            format!("/api/room/{room_id}/channel?limit=abc"),
            format!("/api/channel/{default_ch_id}/event?after_event_id=-1"),
            format!("/api/channel/{default_ch_id}/event?limit=201"),
            format!("/api/channel/{default_ch_id}/snapshot?limit="),
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(&uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY, "uri={uri}");
            assert_eq!(read_json(resp).await["code"], "validation_error");
        }

        // P0-3 & P1-3: clear checks X-Conflua-Session-Id, connected_sessions failure (503) & retires dead members
        let now = Utc::now();
        for (sid, rt) in [
            ("sess-alive", "legacy"),
            ("sess-dead", "codex"),
            ("sess-external", "claude"),
        ] {
            storage
                .upsert_session(
                    &room_id,
                    &Session {
                        id: sid.into(),
                        name: sid.into(),
                        provider: "codex".into(),
                        runtime: rt.into(),
                        model: None,
                        reasoning_effort: None,
                        presence: Presence::Available,
                        observed_at: Some(now),
                        can_rename: false,
                    },
                )
                .await
                .unwrap();
        }
        storage
            .insert_member(
                &room_id,
                &default_ch_id,
                &Member {
                    id: "ag-alive".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-alive".into()),
                    group_id: None,
                    name: "Alive".into(),
                    initials: "A".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                &room_id,
                &default_ch_id,
                &Member {
                    id: "ag-dead".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-dead".into()),
                    group_id: None,
                    name: "Dead".into(),
                    initials: "D".into(),
                    presence: Presence::Offline,
                    activity: String::new(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member(
                &room_id,
                &default_ch_id,
                &Member {
                    id: "ag-external".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-external".into()),
                    group_id: None,
                    name: "External".into(),
                    initials: "E".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "claude".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::External,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        // Unbound caller rejected with 404 session_not_joined
        let unauth_clear = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{default_ch_id}/clear"))
                    .header("x-conflua-session-id", "not-in-channel")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_clear.status(), StatusCode::NOT_FOUND);
        assert_eq!(read_json(unauth_clear).await["code"], "session_not_joined");

        // Runtime failure on connected_sessions -> 503 session_metadata_unavailable
        *adapter.reachable.lock().unwrap() = None;
        let fail_clear = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{default_ch_id}/clear"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fail_clear.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            read_json(fail_clear).await["code"],
            "session_metadata_unavailable"
        );

        // Reachable = {sess-alive} -> ag-dead retired, removedMembers = 1
        let mut reachable_set = std::collections::HashSet::new();
        reachable_set.insert("sess-alive".to_string());
        *adapter.reachable.lock().unwrap() = Some(reachable_set);
        let ok_clear = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{default_ch_id}/clear"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_clear.status(), StatusCode::OK);
        let clear_body = read_json(ok_clear).await;
        assert_eq!(clear_body["removedMembers"], 1);
        assert!(storage
            .find_member(&room_id, &default_ch_id, "ag-dead")
            .await
            .unwrap()
            .is_none());
        assert!(storage
            .find_member(&room_id, &default_ch_id, "ag-alive")
            .await
            .unwrap()
            .is_some());
        // External session member is preserved even though sess-external is not in connected_sessions
        assert!(storage
            .find_member(&room_id, &default_ch_id, "ag-external")
            .await
            .unwrap()
            .is_some());

        // Channel with ONLY an external agent member succeeds even when runtime metadata is unavailable
        storage
            .delete_member(&room_id, &default_ch_id, "ag-alive", Utc::now())
            .await
            .unwrap();
        *adapter.reachable.lock().unwrap() = None;
        let ext_only_clear = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{default_ch_id}/clear"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ext_only_clear.status(), StatusCode::OK);
        assert_eq!(read_json(ext_only_clear).await["removedMembers"], 0);
        assert!(storage
            .find_member(&room_id, &default_ch_id, "ag-external")
            .await
            .unwrap()
            .is_some());
        // Clean up external member and restore managed binding for subsequent skills assertion
        storage
            .delete_member(&room_id, &default_ch_id, "ag-external", Utc::now())
            .await
            .unwrap();
        storage
            .insert_member(
                &room_id,
                &default_ch_id,
                &Member {
                    id: "ag-alive-2".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-alive".into()),
                    group_id: None,
                    name: "Alive".into(),
                    initials: "A".into(),
                    presence: Presence::Available,
                    activity: String::new(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        // P1-6: skills falls back to resolve_session_runtime when session not in DB sessions table
        adapter
            .runtime_hints
            .lock()
            .unwrap()
            .insert("sess-alive".to_string(), "grok".to_string());
        let sk_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/channel/{default_ch_id}/skills?force_reload=true"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sk_resp.status(), StatusCode::OK);
        assert_eq!(
            adapter.captured_runtimes.lock().unwrap().as_slice(),
            &["grok".to_string()]
        );
        assert!(*adapter.captured_force_reload.lock().unwrap());

        // P1-2: snapshot rejects missing/empty member_id -> 404 member_not_found & invalid image mode -> 422
        let empty_mid = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/channel/{default_ch_id}/snapshot?member_id="))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(empty_mid.status(), StatusCode::NOT_FOUND);
        assert_eq!(read_json(empty_mid).await["code"], "member_not_found");

        let bad_img_hdr = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/channel/{default_ch_id}/snapshot"))
                    .header("x-conflua-image-paths", "bogus")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_img_hdr.status(), StatusCode::UNPROCESSABLE_ENTITY);

        storage.pool().close().await;
    }

    async fn read_ws_frame(stream: &mut tokio::net::TcpStream) -> (u8, Vec<u8>) {
        use tokio::io::AsyncReadExt as _;

        let mut hdr = [0u8; 2];
        stream.read_exact(&mut hdr).await.unwrap();
        let opcode = hdr[0] & 0x0F;
        let len_byte = hdr[1] & 0x7F;
        let payload_len: usize = if len_byte < 126 {
            len_byte as usize
        } else if len_byte == 126 {
            let mut ext = [0u8; 2];
            stream.read_exact(&mut ext).await.unwrap();
            u16::from_be_bytes(ext) as usize
        } else {
            let mut ext = [0u8; 8];
            stream.read_exact(&mut ext).await.unwrap();
            u64::from_be_bytes(ext) as usize
        };
        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            stream.read_exact(&mut payload).await.unwrap();
        }
        (opcode, payload)
    }

    async fn read_ws_json_timeout(
        stream: &mut tokio::net::TcpStream,
        timeout: std::time::Duration,
    ) -> Value {
        let (opcode, payload) = tokio::time::timeout(timeout, read_ws_frame(stream))
            .await
            .expect("timed out waiting for WebSocket frame");
        assert_eq!(opcode, 1, "expected WebSocket text frame");
        serde_json::from_slice(&payload).unwrap()
    }

    async fn connect_ws(addr: std::net::SocketAddr, path: &str) -> tokio::net::TcpStream {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        let mut byte = [0u8; 1];
        while !resp.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).await.unwrap();
            resp.push(byte[0]);
        }
        let header_str = String::from_utf8_lossy(&resp);
        assert!(
            header_str.starts_with("HTTP/1.1 101"),
            "expected 101 Switching Protocols, got: {header_str}"
        );
        stream
    }

    async fn setup_ws_two_channels() -> (
        tempfile::TempDir,
        Storage,
        AppState,
        axum::Router,
        String,
        String,
        String,
        String,
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("ws-event-stream.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let cfg = AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        let state = AppState::new(cfg, storage.clone()).unwrap();
        let app = build_app(state.clone());

        let now = Utc::now();
        let ws_path = dir.path().to_string_lossy().to_string();
        let room_id = "r_ws_1".to_string();
        let ch1 = "ch_ws_1".to_string();
        let ch2 = "ch_ws_2".to_string();
        let human_id = "m_ws_human".to_string();
        let agent_id = "m_ws_agent".to_string();

        storage
            .insert_room(&Room {
                id: room_id.clone(),
                name: "WS Room".into(),
                workspace_path: ws_path.clone(),
                raw_workspace_path: ws_path.clone(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                &room_id,
                &Session {
                    id: "sess-ws-agent".into(),
                    name: "WS Agent".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
        for (cid, name, is_default) in [(&ch1, "Main", true), (&ch2, "Other", false)] {
            storage
                .insert_channel(&Channel {
                    id: cid.clone(),
                    room_id: room_id.clone(),
                    name: name.into(),
                    description: String::new(),
                    working_path: ws_path.clone(),
                    is_default,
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
                .insert_member(
                    &room_id,
                    cid,
                    &Member {
                        id: human_id.clone(),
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
                        hosting_mode: conflua_domain::models::HostingMode::Managed,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
            storage
                .insert_member(
                    &room_id,
                    cid,
                    &Member {
                        id: agent_id.clone(),
                        kind: MemberKind::Agent,
                        session_id: Some("sess-ws-agent".into()),
                        group_id: None,
                        name: "后端".into(),
                        initials: "后".into(),
                        presence: Presence::Available,
                        activity: String::new(),
                        activity_source: String::new(),
                        observed_at: Some(now),
                        deleted_at: None,
                        hosting_mode: conflua_domain::models::HostingMode::External,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
        }
        (dir, storage, state, app, room_id, ch1, ch2, agent_id)
    }

    #[tokio::test]
    async fn event_stream_ws_wakes_immediately_on_message_and_task_writes() {
        let (_dir, storage, _state, app, _room_id, ch1, _ch2, agent_id) =
            setup_ws_two_channels().await;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_app = app.clone();
        let server = tokio::spawn(async move {
            axum::serve(listener, server_app).await.unwrap();
        });

        let mut ws = connect_ws(
            addr,
            &format!("/api/channel/{ch1}/event/stream?after_event_id=0"),
        )
        .await;

        // Initial page is empty.
        let initial = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
        assert_eq!(initial["events"].as_array().unwrap().len(), 0);
        assert_eq!(initial["hasMore"], false);

        // 1. Publishing a message wakes WS strictly below the 3s keepalive interval.
        let t_msg = tokio::time::Instant::now();
        let msg_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{ch1}/message"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "content": "instant wakeup test",
                            "publicationId": "pub-ws-wakeup-1",
                            "mentionedMemberIds": [agent_id]
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(msg_resp.status(), StatusCode::CREATED);
        let msg_frame = read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(1200)).await;
        assert!(
            t_msg.elapsed() < std::time::Duration::from_millis(1200),
            "message wakeup took {:?}",
            t_msg.elapsed()
        );
        let msg_events = msg_frame["events"].as_array().unwrap();
        assert!(msg_events.iter().any(|ev| ev["kind"] == "message"));

        // 2. Creating a task wakes WS strictly below the 3s keepalive interval.
        let t_task_create = tokio::time::Instant::now();
        let task_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{ch1}/task"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "title": "Instant WS task"
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(task_resp.status(), StatusCode::CREATED);
        let created_task = read_json(task_resp).await;
        let task_id = created_task["id"].as_str().unwrap().to_string();

        let task_create_frame =
            read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(1200)).await;
        assert!(
            t_task_create.elapsed() < std::time::Duration::from_millis(1200),
            "task create wakeup took {:?}",
            t_task_create.elapsed()
        );
        assert!(task_create_frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|ev| ev["kind"] == "task" && ev["entityId"] == task_id));

        // 3. Updating the task wakes WS strictly below the 3s keepalive interval.
        let t_task_patch = tokio::time::Instant::now();
        let patch_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/channel/{ch1}/task/{task_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "status": "in_progress",
                            "note": "working"
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patch_resp.status(), StatusCode::OK);
        let task_patch_frame =
            read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(1200)).await;
        assert!(
            t_task_patch.elapsed() < std::time::Duration::from_millis(1200),
            "task update wakeup took {:?}",
            t_task_patch.elapsed()
        );
        assert!(task_patch_frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|ev| ev["kind"] == "task" && ev["entityId"] == task_id));

        drop(ws);
        server.abort();
        storage.pool().close().await;
    }

    #[tokio::test]
    async fn event_stream_ws_cross_channel_writes_do_not_push_or_starve_keepalive() {
        let (_dir, storage, state, _app, room_id, ch1, ch2, _human_id) =
            setup_ws_two_channels().await;

        let keepalive = std::time::Duration::from_millis(250);
        let ch1_route = ch1.clone();
        let room_route = room_id.clone();
        let router = Router::new()
            .route(
                "/test/event/stream",
                get(move |State(st): State<AppState>, ws: WebSocketUpgrade| {
                    let r = room_route.clone();
                    let c = ch1_route.clone();
                    async move {
                        ws.on_upgrade(move |socket| {
                            run_channel_event_stream_with_keepalive(
                                socket, st, r, c, 0, 100, keepalive,
                            )
                        })
                    }
                }),
            )
            .with_state(state);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });

        let mut ws = connect_ws(addr, "/test/event/stream").await;
        let initial = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
        assert_eq!(initial["events"].as_array().unwrap().len(), 0);
        assert_eq!(initial["nextEventId"], 0);

        // Emit rapid unrelated writes on ch2 every 40ms (> 6x per keepalive window).
        // They must NOT trigger spurious frames on ch1 AND must NOT reset ch1's keepalive deadline.
        let writer_storage = storage.clone();
        let writer_room = room_id.clone();
        let writer_ch2 = ch2.clone();
        let writer = tokio::spawn(async move {
            for idx in 0..10 {
                writer_storage
                    .append_room_event(
                        &writer_room,
                        &writer_ch2,
                        "message",
                        &format!("m-{idx}"),
                        None,
                    )
                    .await
                    .unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            }
        });

        let t_hb1 = tokio::time::Instant::now();
        let hb1 = read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(600)).await;
        let elapsed1 = t_hb1.elapsed();
        assert!(
            elapsed1 >= std::time::Duration::from_millis(180),
            "cross-channel writes must not cause early spurious push on ch1 (got frame in {elapsed1:?})"
        );
        assert!(
            elapsed1 < std::time::Duration::from_millis(480),
            "cross-channel writes must not starve keepalive deadline (got frame in {elapsed1:?})"
        );
        assert_eq!(hb1["events"].as_array().unwrap().len(), 0);
        assert_eq!(hb1["nextEventId"], 0);
        assert_eq!(hb1["hasMore"], false);
        assert_eq!(hb1["resyncRequired"], false);

        // Second idle keepalive also arrives on schedule without disconnect.
        let hb2 = read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(600)).await;
        assert_eq!(hb2["events"].as_array().unwrap().len(), 0);
        assert_eq!(hb2["nextEventId"], 0);

        writer.await.unwrap();
        drop(ws);
        server.abort();
        storage.pool().close().await;
    }

    #[tokio::test]
    async fn event_stream_ws_production_3s_keepalive_stays_alive_and_wakes_after_idle() {
        let (_dir, storage, _state, app, _room_id, ch1, _ch2, agent_id) =
            setup_ws_two_channels().await;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_app = app.clone();
        let server = tokio::spawn(async move {
            axum::serve(listener, server_app).await.unwrap();
        });

        let mut ws = connect_ws(
            addr,
            &format!("/api/channel/{ch1}/event/stream?after_event_id=0"),
        )
        .await;
        let initial = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(1)).await;
        assert_eq!(initial["events"].as_array().unwrap().len(), 0);

        // Production 3s keepalive arrives strictly below frontend 6s watchdog, with empty heartbeat payload.
        let t_idle = tokio::time::Instant::now();
        let hb = read_ws_json_timeout(&mut ws, std::time::Duration::from_secs(5)).await;
        let idle_elapsed = t_idle.elapsed();
        assert!(
            idle_elapsed >= std::time::Duration::from_millis(2500)
                && idle_elapsed < std::time::Duration::from_millis(4500),
            "expected ~3s keepalive interval, got {idle_elapsed:?}"
        );
        assert_eq!(hb["events"].as_array().unwrap().len(), 0);
        assert_eq!(hb["hasMore"], false);
        assert_eq!(hb["resyncRequired"], false);

        // After idle keepalive, connection remains live and wakes strictly below the 3s keepalive on new write.
        let t_wake = tokio::time::Instant::now();
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/channel/{ch1}/message"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "content": "post-idle wakeup",
                            "publicationId": "pub-ws-post-idle-1",
                            "mentionedMemberIds": [agent_id]
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let wake_frame =
            read_ws_json_timeout(&mut ws, std::time::Duration::from_millis(1200)).await;
        assert!(
            t_wake.elapsed() < std::time::Duration::from_millis(1200),
            "post-idle wakeup took {:?}",
            t_wake.elapsed()
        );
        assert!(wake_frame["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|ev| ev["kind"] == "message"));

        drop(ws);
        server.abort();
        storage.pool().close().await;
    }

    #[tokio::test]
    async fn concurrent_activity_and_metadata_aggregation_returns_consistent_summary() {
        let (_dir, storage, state, app, room_id, ch1, _ch2, agent_id) =
            setup_ws_two_channels().await;

        // Publish two messages targeting the agent to generate messages, deliveries, and events.
        for idx in 1..=2 {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/channel/{ch1}/message"))
                        .header("content-type", "application/json")
                        .body(Body::from(
                            serde_json::to_vec(&json!({
                                "content": format!("concurrent check {idx}"),
                                "publicationId": format!("pub-concurrent-{idx}"),
                                "mentionedMemberIds": [agent_id]
                            }))
                            .unwrap(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::CREATED);
        }

        let (summary, event_id) = build_activity_fields(&state, &room_id, &ch1).await.unwrap();
        assert_eq!(summary["totalMessages"], 2);
        assert_eq!(summary["queuedCount"], 2);
        assert!(event_id > 0);

        let ch = storage.get_channel(&ch1).await.unwrap();
        let meta = build_metadata_object(&state, &ch).await.unwrap();
        assert_eq!(meta.get("summary").unwrap(), &summary);
        assert_eq!(meta.get("eventId").unwrap(), &json!(event_id));
        assert_eq!(meta.get("room").unwrap()["id"], room_id);
        assert_eq!(meta.get("members").unwrap().as_array().unwrap().len(), 2);

        storage.pool().close().await;
    }
}
