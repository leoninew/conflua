use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    canonical_session_id, validate_group_parent, validate_reference_id, HostingMode, Member,
    MemberGroup, MemberKind, Presence,
};
use conflua_domain::tsid::new_tsid;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::error::{get_req_id, AppError, AppResult, JsonBody, OptionalJsonBody, RequestId};
use crate::state::AppState;

use super::*;

pub(super) async fn create_member(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let name = validate_member_name(&body.name).map_err(|e| AppError::new(e, rid.clone()))?;
    let group_id =
        validate_optional_reference_id(body.group_id).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(ref gid) = group_id {
        let groups = state
            .storage
            .list_member_groups(&ch.room_id, &ch.id)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        let by_id: HashMap<String, MemberGroup> =
            groups.into_iter().map(|g| (g.id.clone(), g)).collect();
        validate_group_parent(&by_id, Some(gid.as_str()), None)
            .map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let initials: String = name.chars().take(2).collect::<String>().to_uppercase();
    let member = Member {
        id: new_tsid(),
        kind: MemberKind::Agent,
        session_id: None,
        group_id,
        name,
        initials,
        presence: Presence::Unknown,
        activity: "未绑定会话".to_string(),
        activity_source: "unknown".to_string(),
        observed_at: Some(Utc::now()),
        deleted_at: None,
        hosting_mode: conflua_domain::models::HostingMode::Managed,
        last_external_seen_at: None,
    };
    state
        .storage
        .insert_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| {
            let mapped = if e.code == "resource_conflict" {
                DomainError::conflict("member_name_conflict", "聊天室中已有同名成员")
            } else {
                e
            };
            AppError::new(mapped, rid.clone())
        })?;
    let _ = state
        .storage
        .append_room_event(&ch.room_id, &ch.id, "member", &member.id, None)
        .await;
    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok((
        StatusCode::CREATED,
        Json(changed_member_json(&member, None, metadata, None)),
    )
        .into_response())
}

pub(super) async fn update_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());

    let validated_name = match body.name {
        None => None,
        Some(None) => {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Member name cannot be null"),
                rid,
            ));
        }
        Some(Some(raw)) => {
            Some(validate_member_name(&raw).map_err(|e| AppError::new(e, rid.clone()))?)
        }
    };

    let validated_session_name = match body.session_name {
        None | Some(None) => None,
        Some(Some(raw)) => Some(
            normalize_session_name(&raw, state.config.session_name_max_length)
                .map_err(|e| AppError::new(e, rid.clone()))?,
        ),
    };

    let requested_group_id = match &body.group_id {
        None | Some(None) => None,
        Some(Some(raw)) => {
            let valid = validate_reference_id(raw).map_err(|e| AppError::new(e, rid.clone()))?;
            Some(valid)
        }
    };

    let update_group = body.group_id.is_some();
    let next_group_id = requested_group_id.clone();

    let target_channel_id = match body.target_channel_id {
        None | Some(None) => None,
        Some(Some(raw)) => {
            if raw.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 128 {
                return Err(AppError::new(
                    DomainError::invalid_input(
                        "validation_error",
                        "Target channel ID cannot be blank",
                    ),
                    rid,
                ));
            }
            Some(trimmed.to_string())
        }
    };

    let next_hosting_mode = match body.hosting_mode {
        None => None,
        Some(None) => {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Hosting mode cannot be null"),
                rid,
            ));
        }
        Some(Some(mode)) => Some(mode),
    };

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let migrating = target_channel_id
        .as_deref()
        .is_some_and(|target| target != ch.id);

    let (result_member, result_channel_id, member_updated, session_id) = if migrating {
        if requested_group_id.is_some() {
            return Err(AppError::new(
                DomainError::invalid_input(
                    "member_migrate_group_forbidden",
                    "迁移成员时不能指定分组，迁移后将自动移出原分组",
                ),
                rid,
            ));
        }
        if let Some(next_mode) = next_hosting_mode {
            let src_member = state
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
            validate_hosting_mode_transition(&src_member, next_mode)
                .map_err(|e| AppError::new(e, rid.clone()))?;
        }
        let target_cid = target_channel_id.as_deref().expect("checked");
        let mut outcome = state
            .storage
            .migrate_member_atomic(
                &ch.room_id,
                &ch.id,
                target_cid,
                &member_id,
                &new_tsid(),
                validated_name.as_deref(),
                Utc::now(),
            )
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        if let Some(next_mode) = next_hosting_mode {
            let prev_mode = outcome.migrated.hosting_mode;
            if prev_mode != next_mode {
                let runtime = resolve_member_runtime(&state, &ch.room_id, &outcome.migrated).await;
                let next_activity = if next_mode == HostingMode::External {
                    external_session_activity_for(&runtime)
                } else {
                    if let Some(ref sid) = outcome.migrated.session_id {
                        state.external_sessions.clear(sid);
                    }
                    session_activity_for(&runtime, Presence::Offline)
                };
                outcome.migrated = state
                    .storage
                    .update_member_hosting_mode_atomic(
                        &ch.room_id,
                        &outcome.target_channel_id,
                        &outcome.migrated.id,
                        next_mode,
                        Some(&next_activity),
                        Utc::now(),
                    )
                    .await
                    .map_err(|e| AppError::new(e, rid.clone()))?;
            }
        }
        let sid = outcome.migrated.session_id.clone();
        (outcome.migrated, outcome.target_channel_id, true, sid)
    } else {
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
        let original = member.clone();
        if let Some(next_mode) = next_hosting_mode {
            validate_hosting_mode_transition(&member, next_mode)
                .map_err(|e| AppError::new(e, rid.clone()))?;
            if member.hosting_mode != next_mode {
                let runtime = resolve_member_runtime(&state, &ch.room_id, &member).await;
                let now = Utc::now();
                if next_mode == HostingMode::External {
                    member.hosting_mode = HostingMode::External;
                    member.activity = external_session_activity_for(&runtime);
                    member.activity_source = runtime;
                    if matches!(member.presence, Presence::Offline | Presence::Unknown) {
                        member.presence = Presence::Available;
                    }
                    if let Some(ref sid) = member.session_id {
                        if state.external_sessions.is_recently_active(sid) {
                            member.last_external_seen_at = Some(now);
                        }
                    }
                    member.observed_at = Some(now);
                } else {
                    member.hosting_mode = HostingMode::Managed;
                    let managed_live = if let Some(ref sid) = member.session_id {
                        state.external_sessions.clear(sid);
                        state
                            .runtime_adapter
                            .active_managed_session_ids()
                            .await
                            .unwrap_or_default()
                            .iter()
                            .any(|active| active.eq_ignore_ascii_case(sid))
                    } else {
                        false
                    };
                    if !managed_live && member.session_id.is_some() {
                        member.presence = Presence::Offline;
                        member.activity = session_activity_for(&runtime, Presence::Offline);
                        member.activity_source = runtime;
                    }
                    member.observed_at = Some(now);
                }
            }
        }
        if let Some(new_name) = validated_name {
            let peers = state
                .storage
                .list_members(&ch.room_id, &ch.id, false)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            if peers
                .iter()
                .any(|p| p.id != member.id && p.name == new_name)
            {
                return Err(AppError::new(
                    DomainError::conflict("member_name_conflict", "聊天室中已有同名成员"),
                    rid,
                ));
            }
            member.initials = new_name.chars().take(2).collect::<String>().to_uppercase();
            member.name = new_name;
        }
        if update_group {
            if let Some(ref gid) = next_group_id {
                let groups = state
                    .storage
                    .list_member_groups(&ch.room_id, &ch.id)
                    .await
                    .map_err(|e| AppError::new(e, rid.clone()))?;
                let by_id: HashMap<String, MemberGroup> =
                    groups.into_iter().map(|g| (g.id.clone(), g)).collect();
                validate_group_parent(&by_id, Some(gid.as_str()), None)
                    .map_err(|e| AppError::new(e, rid.clone()))?;
            }
            member.group_id = next_group_id;
        }
        let updated = member != original;
        if updated {
            state
                .storage
                .update_member(&ch.room_id, &ch.id, &member)
                .await
                .map_err(|e| {
                    let mapped = if e.code == "resource_conflict" {
                        DomainError::conflict("member_name_conflict", "聊天室中已有同名成员")
                    } else {
                        e
                    };
                    AppError::new(mapped, rid.clone())
                })?;
            let _ = state
                .storage
                .append_room_event(&ch.room_id, &ch.id, "member", &member.id, None)
                .await;
        }
        let sid = member.session_id.clone();
        (member, ch.id.clone(), updated, sid)
    };

    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let changed_json = changed_member_json(
        &result_member,
        Some(result_channel_id.as_str()),
        metadata,
        None,
    );

    let Some(new_session_name) = validated_session_name else {
        return Ok(Json(changed_json).into_response());
    };

    let rename_res = match session_id.as_deref() {
        None => Err(SessionRenameErr::Unsupported(
            "该成员未绑定可修改名称的会话".into(),
        )),
        Some(sid) => {
            let _guard = state.session_guard.lock(sid).await;
            rename_codex_session_for_member(&state, &ch.room_id, sid, &new_session_name).await
        }
    };

    match rename_res {
        Ok(()) => {
            let refreshed = build_member_metadata(&state, &ch.room_id, &ch.id)
                .await
                .map_err(|e| AppError::new(e, rid))?;
            Ok(Json(changed_member_json(
                &result_member,
                Some(result_channel_id.as_str()),
                refreshed,
                None,
            ))
            .into_response())
        }
        Err(rename_err) => {
            if member_updated {
                Ok(json_error_response(
                    StatusCode::CONFLICT,
                    json!({
                        "code": "member_update_partial",
                        "error": "成员信息已保存，但会话名称未能更新",
                        "requestId": rid,
                        "outcome": "partial",
                        "details": {
                            "member": changed_json,
                            "sessionRenameError": {
                                "code": rename_err.code(),
                                "error": rename_err.partial_error_message(),
                            },
                        },
                    }),
                    &rid,
                ))
            } else {
                Ok(json_error_response(
                    rename_err.status(),
                    json!({
                        "code": rename_err.code(),
                        "error": rename_err.direct_message(),
                        "requestId": rid,
                    }),
                    &rid,
                ))
            }
        }
    }
}

pub(super) async fn delete_member(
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
    ch.require_active()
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
            DomainError::invalid_input("human_member_delete_forbidden", "不能删除固定用户成员"),
            rid,
        ));
    }
    let now = Utc::now();
    state
        .storage
        .delete_member(&ch.room_id, &ch.id, &member_id, now)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let _ = state
        .storage
        .append_room_event(&ch.room_id, &ch.id, "member", &member_id, None)
        .await;
    if let Some(ref sid) = member.session_id {
        let _ = state
            .storage
            .record_session_changes_for_other_channels(
                &ch.room_id,
                std::slice::from_ref(sid),
                &[&ch.id],
                now,
            )
            .await;
    }
    member.deleted_at = Some(now);
    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;

    // Exact contract: DELETE /api/channel/{ch}/member/{id} retires the member without closing
    // its bound session (use POST /api/channel/{ch}/member/{id}/remove to close the session).
    Ok((
        StatusCode::OK,
        Json(changed_member_json(&member, None, metadata, None)),
    )
        .into_response())
}

pub(super) async fn remove_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    OptionalJsonBody(body_opt): OptionalJsonBody<RemoveMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let body = body_opt.unwrap_or(RemoveMemberBody {
        close_session: true,
        expected_session_id: None,
    });

    let expected_session_id = match body.expected_session_id {
        None => None,
        Some(raw) => {
            if raw.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 128 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Session ID cannot be blank"),
                    rid,
                ));
            }
            let canonical =
                canonical_session_id(trimmed).map_err(|e| AppError::new(e, rid.clone()))?;
            Some(canonical)
        }
    };

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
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
            DomainError::invalid_input("human_member_delete_forbidden", "不能删除固定用户成员"),
            rid,
        ));
    }
    if let Some(ref expected) = expected_session_id {
        let matches = member
            .session_id
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(expected));
        if !matches {
            return Err(AppError::new(
                DomainError::conflict(
                    "session_binding_changed",
                    "成员绑定的会话已变化，请刷新后重试",
                ),
                rid,
            ));
        }
    }

    let now = Utc::now();
    state
        .storage
        .delete_member(&ch.room_id, &ch.id, &member_id, now)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let _ = state
        .storage
        .append_room_event(&ch.room_id, &ch.id, "member", &member_id, None)
        .await;
    if let Some(ref sid) = member.session_id {
        let _ = state
            .storage
            .record_session_changes_for_other_channels(
                &ch.room_id,
                std::slice::from_ref(sid),
                &[&ch.id],
                now,
            )
            .await;
    }
    member.deleted_at = Some(now);
    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let mut session_close_val: Option<Value> = None;
    if body.close_session && member.hosting_mode != HostingMode::External {
        if let Some(ref sid) = member.session_id {
            let _guard = state.session_guard.lock(sid).await;
            let bindings = state
                .storage
                .list_active_session_bindings(sid)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            if !bindings.is_empty() {
                let changed_json = changed_member_json(&member, None, metadata, None);
                let serialized_bindings: Vec<Value> = bindings
                    .into_iter()
                    .map(|b| {
                        json!({
                            "roomId": b.room_id,
                            "channelId": b.channel_id,
                            "memberId": b.member_id,
                            "memberName": b.member_name,
                        })
                    })
                    .collect();
                return Ok(json_error_response(
                    StatusCode::CONFLICT,
                    json!({
                        "code": "session_bound_elsewhere",
                        "error": "该会话仍有绑定，请先解绑或删除相关成员再关闭",
                        "requestId": rid,
                        "outcome": "partial",
                        "sessionId": sid,
                        "member": changed_json,
                        "sessionClose": {
                            "sessionId": sid,
                            "status": "rejected",
                        },
                        "recovery": "query_session",
                        "bindings": serialized_bindings,
                    }),
                    &rid,
                ));
            }
            match close_session_locked(&state, sid).await {
                Ok(status_str) => {
                    session_close_val = Some(json!({
                        "sessionId": sid,
                        "status": status_str,
                    }));
                }
                Err(err) => {
                    let changed_json = changed_member_json(&member, None, metadata, None);
                    let status = if err.is_unknown() {
                        StatusCode::SERVICE_UNAVAILABLE
                    } else {
                        StatusCode::CONFLICT
                    };
                    return Ok(json_error_response(
                        status,
                        json!({
                            "code": err.code(),
                            "error": err.message(),
                            "requestId": rid,
                            "outcome": "partial",
                            "sessionId": sid,
                            "member": changed_json,
                            "sessionClose": {
                                "sessionId": sid,
                                "status": err.status_label(),
                            },
                            "recovery": "query_session",
                        }),
                        &rid,
                    ));
                }
            }
        }
    }

    Ok((
        StatusCode::OK,
        Json(changed_member_json(
            &member,
            None,
            metadata,
            Some(session_close_val.unwrap_or(Value::Null)),
        )),
    )
        .into_response())
}
