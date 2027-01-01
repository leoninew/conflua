use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
use conflua_domain::tsid::new_tsid;
use conflua_workspace::{
    normalize_workspace_identity, normalize_workspace_path, GitWorktreeDriver, RoomWorktreeContext,
};
use serde_json::json;

use super::*;
use crate::error::{get_req_id, AppError, AppResult, JsonBody, QueryParams, RequestId};
use crate::state::AppState;

pub(super) async fn list_rooms(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let mut rooms = state
        .storage
        .list_rooms()
        .await
        .map_err(|e| AppError::new(e, rid))?;
    state.attach_rooms_repository_keys_async(&mut rooms).await;
    Ok(Json(rooms).into_response())
}

pub(super) async fn create_room(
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
        room_kind: conflua_domain::models::RoomKind::Project,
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

pub(super) async fn update_room(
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
        let new_identity = normalize_workspace_identity(&ws_norm);
        if room.is_direct() {
            let locked_identity = normalize_workspace_identity(&room.workspace_path);
            if new_identity != locked_identity {
                return Err(AppError::new(
                    DomainError::conflict(
                        "system_room_protected",
                        "内置默认对话项目的工作目录不可修改",
                    ),
                    rid,
                ));
            }
        } else {
            ws_identity = Some(new_identity);
            room.raw_workspace_path = ws;
            room.workspace_path = ws_norm;
        }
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

pub(super) async fn delete_room(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(query): QueryParams<DeleteCloseQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let room = state
        .storage
        .get_room(&room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if room.is_direct() {
        return Err(AppError::new(
            DomainError::conflict("system_room_protected", "内置默认对话项目不可删除"),
            rid,
        ));
    }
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

pub(super) async fn room_worktree_context(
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
    if room.is_direct() {
        return Ok(Json(RoomWorktreeContext {
            is_git_repo: false,
            is_repository_root: false,
            current_branch: None,
            head_commit: None,
            head_short_commit: None,
            branches: Vec::new(),
            error_code: Some("worktree_not_supported".to_string()),
        })
        .into_response());
    }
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
