use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    validate_group_parent, validate_member_tree, validate_reference_id, HostingMode, MemberGroup,
    MemberKind,
};
use conflua_domain::tsid::new_tsid;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::error::{get_req_id, AppError, AppResult, JsonBody, QueryParams, RequestId};
use crate::state::AppState;

use super::*;

pub(super) async fn get_member_tree(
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
    let mut groups = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_member_tree(&groups, &members).map_err(|e| AppError::new(e, rid.clone()))?;
    if members
        .iter()
        .any(|m| m.deleted_at.is_none() && m.kind == MemberKind::Human && m.group_id.is_some())
    {
        return Err(AppError::new(
            DomainError::conflict("member_tree_corrupt", "成员分组树已损坏"),
            rid,
        ));
    }
    groups.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    members.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    let group_nodes: Vec<Value> = groups.iter().map(member_group_node_json).collect();
    Ok(Json(json!({
        "groups": group_nodes,
        "members": members,
    }))
    .into_response())
}

pub(super) async fn create_group(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateGroupBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let name = validate_group_name_input(&body.name).map_err(|e| AppError::new(e, rid.clone()))?;
    let parent_group_id = validate_optional_reference_id(body.parent_group_id)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let existing = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let by_id: HashMap<String, MemberGroup> =
        existing.into_iter().map(|g| (g.id.clone(), g)).collect();
    validate_group_parent(&by_id, parent_group_id.as_deref(), None)
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let group = MemberGroup {
        id: new_tsid(),
        room_id: ch.room_id,
        channel_id: ch.id,
        name,
        parent_group_id,
        deleted_at: None,
    };
    state
        .storage
        .insert_member_group(&group)
        .await
        .map_err(|e| {
            let mapped = if e.code == "resource_conflict" {
                DomainError::conflict("member_group_name_conflict", "同级分组名称已存在")
            } else {
                e
            };
            AppError::new(mapped, rid)
        })?;
    Ok((StatusCode::CREATED, Json(member_group_node_json(&group))).into_response())
}

pub(super) async fn update_group(
    State(state): State<AppState>,
    Path((channel_id, group_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateGroupBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let next_name = match body.name {
        None => None,
        Some(None) => {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Group name cannot be null"),
                rid,
            ));
        }
        Some(Some(raw)) => {
            Some(validate_group_name_input(&raw).map_err(|e| AppError::new(e, rid.clone()))?)
        }
    };
    let next_parent = match body.parent_group_id {
        None => None,
        Some(None) => Some(None),
        Some(Some(raw)) => {
            let valid = validate_reference_id(&raw).map_err(|e| AppError::new(e, rid.clone()))?;
            Some(Some(valid))
        }
    };

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let groups = state
        .storage
        .list_member_groups(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let by_id: HashMap<String, MemberGroup> =
        groups.into_iter().map(|g| (g.id.clone(), g)).collect();
    let original = by_id.get(&group_id).cloned().ok_or_else(|| {
        AppError::new(
            DomainError::not_found("member_group_not_found", "成员分组不存在"),
            rid.clone(),
        )
    })?;
    let mut group = original.clone();
    if let Some(name) = next_name {
        group.name = name;
    }
    if let Some(parent) = next_parent {
        group.parent_group_id = parent;
    }
    validate_group_parent(&by_id, group.parent_group_id.as_deref(), Some(&group.id))
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if by_id.values().any(|peer| {
        peer.id != group.id
            && peer.parent_group_id == group.parent_group_id
            && peer.name == group.name
    }) {
        return Err(AppError::new(
            DomainError::conflict("member_group_name_conflict", "同级分组名称已存在"),
            rid,
        ));
    }
    if group != original {
        state
            .storage
            .update_member_group(&group)
            .await
            .map_err(|e| {
                let mapped = if e.code == "resource_conflict" {
                    DomainError::conflict("member_group_name_conflict", "同级分组名称已存在")
                } else {
                    e
                };
                AppError::new(mapped, rid)
            })?;
    }
    Ok(Json(member_group_node_json(&group)).into_response())
}

pub(super) async fn delete_group(
    State(state): State<AppState>,
    Path((channel_id, group_id)): Path<(String, String)>,
    QueryParams(query): QueryParams<DeleteGroupQuery>,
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
    let now = Utc::now();
    let deleted = state
        .storage
        .delete_member_group_subtree_atomic(
            &ch.room_id,
            &ch.id,
            &group_id,
            query.confirm_contents,
            now,
        )
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let removed_sids: Vec<String> = deleted
        .removed_members
        .iter()
        .filter_map(|m| m.session_id.clone())
        .collect();
    if !removed_sids.is_empty() {
        let _ = state
            .storage
            .record_session_changes_for_other_channels(&ch.room_id, &removed_sids, &[&ch.id], now)
            .await;
    }

    if query.close_session {
        let mut seen_sessions = HashSet::new();
        let mut failures: Vec<(String, SessionCloseErr)> = Vec::new();
        for member in &deleted.removed_members {
            if member.hosting_mode == HostingMode::External {
                continue;
            }
            if let Some(ref sid) = member.session_id {
                if seen_sessions.insert(sid.to_ascii_lowercase()) {
                    if let Err(err) = close_session_if_unreferenced(&state, sid).await {
                        failures.push((sid.clone(), err));
                    }
                }
            }
        }
        if !failures.is_empty() {
            let has_unknown = failures.iter().any(|(_, e)| e.is_unknown());
            let status = if has_unknown {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::CONFLICT
            };
            let serialized_failures: Vec<Value> = failures
                .into_iter()
                .map(|(sid, err)| {
                    json!({
                        "sessionId": sid,
                        "code": err.code(),
                        "status": err.status_label(),
                        "bindings": [],
                    })
                })
                .collect();
            return Ok(json_error_response(
                status,
                json!({
                    "code": "member_group_removal_partial",
                    "error": "分组及成员已删除，但部分关联会话未能确认关闭",
                    "requestId": rid,
                    "outcome": "partial",
                    "groupId": group_id,
                    "sessionCloseFailures": serialized_failures,
                }),
                &rid,
            ));
        }
    }

    // Exact contract: DELETE /api/channel/{ch}/member/group/{gid} returns 204.
    Ok(StatusCode::NO_CONTENT.into_response())
}
