use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    canonical_session_id, validate_group_parent, AgentRuntime, HostingMode, Member, MemberGroup,
    MemberKind, Presence, Session,
};
use conflua_domain::tsid::new_tsid;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::error::{get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::state::AppState;

use super::*;

async fn inspect_session_for_external_binding(
    state: &AppState,
    sid: &str,
    runtime: AgentRuntime,
    channel_cwd: &str,
    existing_session: Option<Session>,
    now: DateTime<Utc>,
) -> Result<Session, DomainError> {
    let existing_model = existing_session.as_ref().and_then(|s| s.model.clone());
    let existing_name = existing_session.as_ref().map(|s| s.name.clone());

    if let Ok(Some(inspected)) = state
        .runtime_adapter
        .inspect_session(sid, Some(runtime.as_str()))
        .await
    {
        let returned_id = inspected
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if returned_id != Some(sid) {
            return Err(
                DomainError::conflict("session_identity_mismatch", "返回的会话身份不匹配")
                    .with_extra("sessionId", json!(sid)),
            );
        }
        let archived = inspected
            .get("archived")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if archived {
            return Err(DomainError::conflict(
                "session_archived",
                "会话已归档；请在原会话客户端恢复后刷新",
            )
            .with_extra("sessionId", json!(sid)));
        }
        let status = inspected
            .get("status")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("idle");
        if status == "error" {
            return Err(
                DomainError::conflict("session_error", "会话状态异常；请检查原会话后刷新")
                    .with_extra("sessionId", json!(sid)),
            );
        }
        if let Some(dir) = inspected
            .get("cwd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !workspace_paths_match(dir, channel_cwd).await {
                return Err(DomainError::conflict(
                    "session_directory_mismatch",
                    "会话工作目录与频道工作目录不一致或无法核验",
                )
                .with_extra("sessionId", json!(sid)));
            }
        }
        let item_rt = inspected
            .get("runtime")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(runtime.as_str())
            .to_string();
        let item_provider = inspected
            .get("provider")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&item_rt)
            .to_string();
        let item_name = inspected
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or(existing_name)
            .unwrap_or_else(|| sid.to_string());
        let item_model = inspected
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or(existing_model);
        return Ok(Session {
            id: sid.to_string(),
            name: item_name,
            provider: item_provider,
            can_rename: item_rt == "codex",
            runtime: item_rt,
            model: item_model,
            reasoning_effort: None,
            presence: Presence::Available,
            observed_at: Some(now),
        });
    }

    let rt_str = runtime.as_str().to_string();
    Ok(Session {
        id: sid.to_string(),
        name: existing_name.unwrap_or_else(|| sid.to_string()),
        provider: rt_str.clone(),
        can_rename: runtime == AgentRuntime::Codex,
        runtime: rt_str,
        model: existing_model,
        reasoning_effort: None,
        presence: Presence::Available,
        observed_at: Some(now),
    })
}

async fn inspect_session_for_binding(
    state: &AppState,
    sid: &str,
    runtime: AgentRuntime,
    channel_cwd: &str,
    existing_model: Option<String>,
    now: DateTime<Utc>,
) -> Result<Session, DomainError> {
    let inspected = state
        .runtime_adapter
        .inspect_session(sid, Some(runtime.as_str()))
        .await
        .map_err(|_| {
            DomainError::unavailable(
                "session_metadata_unavailable",
                "无法读取会话信息，请刷新后重试",
            )
        })?
        .ok_or_else(|| {
            DomainError::unavailable(
                "session_metadata_unavailable",
                "无法读取会话信息，请刷新后重试",
            )
        })?;

    let returned_id = inspected
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if returned_id != Some(sid) {
        return Err(
            DomainError::conflict("session_identity_mismatch", "返回的会话身份不匹配")
                .with_extra("sessionId", json!(sid)),
        );
    }

    let archived = inspected
        .get("archived")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let status = inspected
        .get("status")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("unavailable");
    if archived {
        return Err(DomainError::conflict(
            "session_archived",
            "会话已归档；请在原会话客户端恢复后刷新",
        )
        .with_extra("sessionId", json!(sid)));
    }
    if status == "error" {
        return Err(
            DomainError::conflict("session_error", "会话状态异常；请检查原会话后刷新")
                .with_extra("sessionId", json!(sid)),
        );
    }
    let usable = inspected
        .get("usable")
        .and_then(Value::as_bool)
        .unwrap_or(!archived && matches!(status, "idle" | "active" | "offline"));
    if !usable || !matches!(status, "idle" | "active" | "offline") {
        let msg = if runtime == AgentRuntime::Codex {
            "未接入当前消息通道，可能未运行或在独立实例中运行；请使用共享 daemon 打开此会话后刷新"
        } else {
            "托管会话当前不可用，请检查 CLI 配置后刷新"
        };
        return Err(
            DomainError::conflict("session_not_connected", msg).with_extra("sessionId", json!(sid))
        );
    }

    let item_cwd = inspected
        .get("cwd")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let cwd_matches = match item_cwd {
        Some(dir) => workspace_paths_match(dir, channel_cwd).await,
        None => false,
    };
    if !cwd_matches {
        return Err(DomainError::conflict(
            "session_directory_mismatch",
            "会话工作目录与频道工作目录不一致或无法核验",
        )
        .with_extra("sessionId", json!(sid)));
    }

    let item_rt = inspected
        .get("runtime")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(runtime.as_str())
        .to_string();
    let item_provider = inspected
        .get("provider")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&item_rt)
        .to_string();
    let item_name = inspected
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(sid)
        .to_string();
    let item_model = inspected
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or(existing_model);

    let item_effort = inspected
        .get("reasoningEffort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    Ok(Session {
        id: sid.to_string(),
        name: item_name,
        provider: item_provider,
        can_rename: item_rt == "codex",
        runtime: item_rt,
        model: item_model,
        reasoning_effort: item_effort,
        presence: presence_from_session_status(status, archived),
        observed_at: Some(now),
    })
}

pub(super) async fn add_member(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<AddMemberBody>,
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
    let room = state
        .storage
        .get_room(&ch.room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let cwd = if ch.working_path.is_empty() {
        room.workspace_path.clone()
    } else {
        ch.working_path.clone()
    };

    let now = Utc::now();
    let top_hosting_mode = body.hosting_mode;
    let (session, created_new_session, effective_hosting_mode, _session_guard) = match body.session
    {
        AddMemberSessionBody::Existing {
            id,
            runtime,
            hosting_mode: session_hosting_mode,
        } => {
            let effective_mode = match (top_hosting_mode, session_hosting_mode) {
                (Some(a), Some(b)) if a != b => {
                    return Err(AppError::new(
                        DomainError::invalid_input(
                            "validation_error",
                            "hostingMode 参数冲突，请仅指定一个一致的值",
                        ),
                        rid,
                    ));
                }
                (Some(a), _) => a,
                (None, Some(b)) => b,
                (None, None) => HostingMode::Managed,
            };
            if id.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let sid_trimmed = id.trim();
            if sid_trimmed.is_empty() || sid_trimmed.chars().count() > 128 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Session ID cannot be blank"),
                    rid,
                ));
            }
            let sid =
                canonical_session_id(sid_trimmed).map_err(|e| AppError::new(e, rid.clone()))?;
            let rt = parse_strict_runtime(&runtime).map_err(|e| AppError::new(e, rid.clone()))?;

            let guard = state.session_guard.lock(&sid).await;
            let existing_session = state
                .storage
                .find_session(&ch.room_id, &sid)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            let session = if effective_mode == HostingMode::External {
                inspect_session_for_external_binding(&state, &sid, rt, &cwd, existing_session, now)
                    .await
                    .map_err(|e| AppError::new(e, rid.clone()))?
            } else {
                let existing_model = existing_session.and_then(|s| s.model);
                inspect_session_for_binding(&state, &sid, rt, &cwd, existing_model, now)
                    .await
                    .map_err(|e| AppError::new(e, rid.clone()))?
            };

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
            let existing_members = state
                .storage
                .list_members(&ch.room_id, &ch.id, false)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            if existing_members.iter().any(|m| m.name == name) {
                return Err(AppError::new(
                    DomainError::conflict("member_name_conflict", "聊天室中已有同名成员"),
                    rid,
                ));
            }
            if existing_members.iter().any(|m| {
                m.session_id
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&sid))
            }) {
                return Err(AppError::new(
                    DomainError::conflict("member_session_conflict", "该会话已加入本频道"),
                    rid,
                ));
            }
            (session, false, effective_mode, guard)
        }
        AddMemberSessionBody::New {
            model,
            runtime,
            reasoning_effort,
            hosting_mode: session_hosting_mode,
        } => {
            if top_hosting_mode == Some(HostingMode::External)
                || session_hosting_mode == Some(HostingMode::External)
            {
                return Err(AppError::new(
                    DomainError::invalid_input(
                        "validation_error",
                        "新建托管会话不支持 external 模式",
                    ),
                    rid,
                ));
            }
            let rt = parse_strict_runtime(&runtime).map_err(|e| AppError::new(e, rid.clone()))?;
            let (model_trimmed, effort) = sessions::resolve_new_session_model_and_effort(
                &state,
                rt,
                model.as_deref(),
                reasoning_effort.as_deref(),
                &rid,
            )
            .await?;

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
            let existing_members = state
                .storage
                .list_members(&ch.room_id, &ch.id, false)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            if existing_members.iter().any(|m| m.name == name) {
                return Err(AppError::new(
                    DomainError::conflict("member_name_conflict", "聊天室中已有同名成员"),
                    rid,
                ));
            }

            let created = state
                .runtime_adapter
                .create_session(rt.as_str(), &cwd, Some(&model_trimmed), effort.as_deref())
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;
            let sid = created
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AppError::new(
                        DomainError::unavailable("session_create_unknown", "创建会话未返回会话 ID")
                            .with_extra("outcome", json!("unknown"))
                            .with_extra("sessionId", Value::Null)
                            .with_extra("recovery", json!("list_sessions")),
                        rid.clone(),
                    )
                })?
                .to_string();
            let guard = state.session_guard.lock(&sid).await;
            let item_rt = created
                .get("runtime")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(rt.as_str())
                .to_string();
            let item_provider = created
                .get("provider")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&item_rt)
                .to_string();
            let item_name = created
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&sid)
                .to_string();
            let status = created
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("idle");
            let item_model = created
                .get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .or(Some(model_trimmed));
            let item_effort = created
                .get("reasoningEffort")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .or(effort);
            let presence = match presence_from_session_status(status, false) {
                Presence::Unknown => Presence::Available,
                other => other,
            };
            (
                Session {
                    id: sid,
                    name: item_name,
                    provider: item_provider,
                    can_rename: item_rt == "codex",
                    runtime: item_rt,
                    model: item_model,
                    reasoning_effort: item_effort,
                    presence,
                    observed_at: Some(now),
                },
                true,
                HostingMode::Managed,
                guard,
            )
        }
    };

    if let Err(err) = state.storage.upsert_session(&ch.room_id, &session).await {
        if created_new_session {
            return Ok(member_add_partial_response(&session.id, &rid));
        }
        return Err(AppError::new(err, rid));
    }
    state
        .runtime_adapter
        .remember_session_runtime(&session.id, &session.runtime);

    let initials: String = name.chars().take(2).collect::<String>().to_uppercase();
    let (member_presence, activity, last_external_seen_at) =
        if effective_hosting_mode == HostingMode::External {
            (
                Presence::Available,
                external_session_activity_for(&session.runtime),
                state
                    .external_sessions
                    .is_recently_active(&session.id)
                    .then_some(now),
            )
        } else {
            (
                session.presence,
                session_activity_for(&session.runtime, session.presence),
                None,
            )
        };
    let member = Member {
        id: new_tsid(),
        kind: MemberKind::Agent,
        session_id: Some(session.id.clone()),
        group_id,
        name,
        initials,
        presence: member_presence,
        activity,
        activity_source: session.runtime.clone(),
        observed_at: Some(now),
        deleted_at: None,
        hosting_mode: effective_hosting_mode,
        last_external_seen_at,
    };

    if let Err(err) = state
        .storage
        .insert_member(&ch.room_id, &ch.id, &member)
        .await
    {
        if created_new_session {
            return Ok(member_add_partial_response(&session.id, &rid));
        }
        let mapped = if err.code == "resource_conflict" {
            if err.message.to_ascii_lowercase().contains("session") {
                DomainError::conflict("member_session_conflict", "该会话已加入本频道")
            } else {
                DomainError::conflict("member_name_conflict", "聊天室中已有同名成员")
            }
        } else {
            err
        };
        return Err(AppError::new(mapped, rid));
    }

    let _ = state
        .storage
        .append_room_event(&ch.room_id, &ch.id, "member", &member.id, None)
        .await;
    let _ = state
        .storage
        .record_session_changes_for_other_channels(&ch.room_id, &[session.id], &[&ch.id], now)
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

fn member_add_partial_response(session_id: &str, rid: &str) -> Response {
    json_error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({
            "code": "member_add_failed",
            "error": "会话已创建，添加成员失败",
            "requestId": rid,
            "outcome": "partial",
            "sessionId": session_id,
        }),
        rid,
    )
}

pub(super) async fn bind_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<BindMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if body.session_id.contains('\0') {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let sid_trimmed = body.session_id.trim();
    if sid_trimmed.is_empty() || sid_trimmed.chars().count() > 128 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Session ID cannot be blank"),
            rid,
        ));
    }
    let sid = canonical_session_id(sid_trimmed).map_err(|e| AppError::new(e, rid.clone()))?;
    let runtime = match body.runtime.as_deref() {
        Some(raw) => parse_strict_runtime(raw).map_err(|e| AppError::new(e, rid.clone()))?,
        None => AgentRuntime::Codex,
    };

    let _session_guard = state.session_guard.lock(&sid).await;

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let room = state
        .storage
        .get_room(&ch.room_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let cwd = if ch.working_path.is_empty() {
        room.workspace_path.clone()
    } else {
        ch.working_path.clone()
    };

    let active_members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut member = active_members
        .iter()
        .find(|m| m.id == member_id)
        .cloned()
        .ok_or_else(|| {
            AppError::new(
                DomainError::not_found("member_not_found", "成员不存在"),
                rid.clone(),
            )
        })?;
    let hosting_mode = body.hosting_mode.unwrap_or(HostingMode::Managed);
    if member.kind == MemberKind::Human {
        if hosting_mode == HostingMode::External {
            return Err(AppError::new(
                DomainError::invalid_input(
                    "human_member_hosting_mode_forbidden",
                    "不能给固定用户成员设置外部会话模式",
                ),
                rid,
            ));
        }
        return Err(AppError::new(
            DomainError::conflict("human_member_bind_forbidden", "不能给固定用户成员绑定会话"),
            rid,
        ));
    }
    if member.session_id.is_some() {
        return Err(AppError::new(
            DomainError::conflict("member_session_conflict", "该成员已绑定会话，请先解绑"),
            rid,
        ));
    }
    if active_members.iter().any(|m| {
        m.id != member.id
            && m.session_id
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(&sid))
    }) {
        return Err(AppError::new(
            DomainError::conflict("member_session_conflict", "该会话已加入本频道"),
            rid,
        ));
    }

    let now = Utc::now();
    let existing_session = state
        .storage
        .find_session(&ch.room_id, &sid)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let session = if hosting_mode == HostingMode::External {
        inspect_session_for_external_binding(&state, &sid, runtime, &cwd, existing_session, now)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
    } else {
        let existing_model = existing_session.and_then(|s| s.model);
        inspect_session_for_binding(&state, &sid, runtime, &cwd, existing_model, now)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
    };

    // Re-check active channel & working_path after runtime inspection.
    let latest_ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    latest_ch
        .require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let latest_cwd = if latest_ch.working_path.is_empty() {
        room.workspace_path.clone()
    } else {
        latest_ch.working_path.clone()
    };
    if !workspace_paths_match(&latest_cwd, &cwd).await {
        return Err(AppError::new(
            DomainError::conflict("session_directory_mismatch", "频道工作目录已变化"),
            rid,
        ));
    }

    state
        .storage
        .upsert_session(&ch.room_id, &session)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    state
        .runtime_adapter
        .remember_session_runtime(&session.id, &session.runtime);
    member.session_id = Some(session.id.clone());
    member.hosting_mode = hosting_mode;
    if hosting_mode == HostingMode::External {
        member.presence = Presence::Available;
        member.activity = external_session_activity_for(&session.runtime);
        member.last_external_seen_at = state
            .external_sessions
            .is_recently_active(&session.id)
            .then_some(now);
    } else {
        member.presence = session.presence;
        member.activity = session_activity_for(&session.runtime, session.presence);
        member.last_external_seen_at = None;
    }
    member.activity_source = session.runtime.clone();
    member.observed_at = Some(now);
    state
        .storage
        .update_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| {
            let mapped = if e.code == "resource_conflict" {
                DomainError::conflict("member_session_conflict", "该会话已加入本频道")
            } else {
                e
            };
            AppError::new(mapped, rid.clone())
        })?;
    let _ = state
        .storage
        .append_room_event(&ch.room_id, &ch.id, "member", &member.id, None)
        .await;
    let _ = state
        .storage
        .record_session_changes_for_other_channels(&ch.room_id, &[session.id], &[&ch.id], now)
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

pub(super) async fn unbind_member(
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
            DomainError::conflict("human_member_unbind_forbidden", "不能解绑固定用户成员"),
            rid,
        ));
    }
    let old_sid = match member
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(sid) => sid.to_string(),
        None => {
            return Err(AppError::new(
                DomainError::conflict("member_not_bound", "该成员当前未绑定会话"),
                rid,
            ));
        }
    };
    let now = Utc::now();
    member.session_id = None;
    member.hosting_mode = HostingMode::Managed;
    member.last_external_seen_at = None;
    member.presence = Presence::Unknown;
    member.activity = "未绑定会话".to_string();
    member.activity_source = "member".to_string();
    member.observed_at = Some(now);
    state
        .storage
        .update_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let _ = state
        .storage
        .append_room_event(&ch.room_id, &ch.id, "member", &member.id, None)
        .await;
    let _ = state
        .storage
        .record_session_changes_for_other_channels(&ch.room_id, &[old_sid], &[&ch.id], now)
        .await;
    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(changed_member_json(&member, None, metadata, None)).into_response())
}
