use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Channel, ChannelStatus, MemberKind, WorkspaceKind};
use conflua_domain::tsid::new_tsid;
use conflua_workspace::{
    normalize_workspace_path, normalize_worktree_base_branch, normalize_worktree_name,
    GitWorktreeDriver,
};
use serde_json::{json, Value};

use super::events_ws::build_metadata_object;
use super::*;
use crate::error::{
    get_req_id, validate_caller_session, AppError, AppResult, JsonBody, OptionalJsonBody,
    QueryParams, RequestId,
};
use crate::state::AppState;

pub(super) async fn list_channels(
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

pub(super) async fn issue_channel_id(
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

pub(super) async fn create_channel(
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

    if body.use_worktree && room.is_direct() {
        return Err(AppError::new(
            DomainError::conflict(
                "worktree_not_supported",
                "内置默认对话项目不支持创建 Git Worktree 频道",
            ),
            rid,
        ));
    }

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

pub(super) async fn get_channel(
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

pub(super) async fn update_channel(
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

pub(super) async fn delete_channel(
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

    state
        .direct_streams
        .invalidate_channel(&ch.id, Some("channel deleted".to_string()));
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

pub(super) async fn archive_channel(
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

pub(super) async fn unarchive_channel(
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

pub(super) async fn channel_worktree_preview(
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

pub(super) async fn channel_clear(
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

    state
        .direct_streams
        .invalidate_channel(&ch.id, Some("channel cleared".to_string()));
    let _ = state
        .storage
        .clear_direct_channel_state(&ch.room_id, &ch.id)
        .await;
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
