use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::models::{
    canonical_session_id, AgentRuntime, Channel, HostingMode, Member, MemberKind, Presence, Session,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    build_member_metadata, changed_member_json, default_codex, is_session_not_found_error,
    json_error_response, parse_strict_runtime, presence_from_session_status,
    rename_codex_session_rpc, session_activity_for, workspace_paths_match, GetSessionQuery,
    RenameSessionBody, RuntimeQuery, SessionModelsQuery,
};
use crate::error::{
    get_req_id, validate_caller_session, AppError, AppResult, JsonBody, QueryParams, RequestId,
};
use crate::state::AppState;

/// Validate that a workspace path is an absolute POSIX, Windows drive, or UNC path,
/// matching Python `normalize_workspace_path`.
fn normalize_absolute_workspace_path(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Working path cannot be blank",
        ));
    }
    let bytes = trimmed.as_bytes();
    let is_windows_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if is_windows_drive {
        let third = bytes.get(2).copied();
        if third != Some(b'\\') && third != Some(b'/') {
            return Err(DomainError::invalid_input(
                "workspace_path_not_absolute",
                "请输入工作目录的绝对路径",
            ));
        }
        let drive = &trimmed[..2];
        let rest = trimmed[2..].replace('\\', "/");
        let mut stack: Vec<&str> = Vec::new();
        for part in rest.split('/') {
            match part {
                "" | "." => continue,
                ".." => {
                    stack.pop();
                }
                other => stack.push(other),
            }
        }
        return Ok(format!("{drive}/{}", stack.join("/")));
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Ok(trimmed.replace('\\', "/"));
    }
    if !trimmed.starts_with('/') {
        return Err(DomainError::invalid_input(
            "workspace_path_not_absolute",
            "请输入工作目录的绝对路径",
        ));
    }
    let mut stack: Vec<&str> = Vec::new();
    for part in trimmed.split('/') {
        match part {
            "" | "." => continue,
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    if stack.is_empty() {
        Ok("/".to_string())
    } else {
        Ok(format!("/{}", stack.join("/")))
    }
}

fn session_close_error_response(session_id: &str, err: DomainError, rid: &str) -> Response {
    let (status, code, outcome) = if is_session_not_found_error(&err) {
        (StatusCode::CONFLICT, "session_not_found", "rejected")
    } else if err.code == "session_close_unsupported" {
        (
            StatusCode::CONFLICT,
            "session_close_unsupported",
            "rejected",
        )
    } else if err.code == "session_close_unconfirmed" {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "session_close_unconfirmed",
            "unknown",
        )
    } else if matches!(
        err.kind,
        DomainErrorKind::Conflict | DomainErrorKind::InvalidInput
    ) || err.code == "runtime_rpc_rejected"
    {
        let mapped = match err.code.as_str() {
            "codex_daemon_unavailable"
            | "antigravity_unavailable"
            | "grok_unavailable"
            | "runtime_unavailable" => err.code.as_str(),
            _ => "session_close_rejected",
        };
        (StatusCode::CONFLICT, mapped, "rejected")
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "session_close_unknown",
            "unknown",
        )
    };
    let error_msg = if status.is_server_error() {
        "Service Unavailable"
    } else {
        err.message.as_str()
    };
    json_error_response(
        status,
        json!({
            "code": code,
            "error": error_msg,
            "requestId": rid,
            "outcome": outcome,
            "sessionId": session_id,
            "recovery": "query_session",
        }),
        rid,
    )
}

async fn get_session_member(
    State(state): State<AppState>,
    Path((channel_id, session_id)): Path<(String, String)>,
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateSessionBody {
    #[serde(default = "default_codex")]
    runtime: String,
    #[serde(alias = "cwd", alias = "working_path")]
    working_path: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default, alias = "reasoning_effort")]
    reasoning_effort: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateSessionModelBody {
    #[serde(default, alias = "session_id")]
    session_id: Option<String>,
    model: String,
    #[serde(default, alias = "reasoning_effort")]
    reasoning_effort: Option<String>,
}

struct ResolvedMemberSession {
    room_id: String,
    session_id: String,
    cwd: String,
    runtime: String,
    hosting_mode: HostingMode,
    session: Option<Session>,
}

async fn resolve_member_session(
    state: &AppState,
    channel_id: &str,
    member_id: &str,
    rid: &str,
    active_only: bool,
    unsupported_conflict: Option<(&str, &str)>,
) -> Result<ResolvedMemberSession, AppError> {
    let ch = state
        .storage
        .get_channel(channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.to_string()))?;
    if active_only {
        ch.require_active()
            .map_err(|e| AppError::new(e, rid.to_string()))?;
    }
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
    let sid = match (&member.kind, member.session_id.as_deref()) {
        (MemberKind::Agent, Some(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => {
            let err = match unsupported_conflict {
                Some((code, msg)) => DomainError::conflict(code, msg),
                None => DomainError::invalid_input(
                    "member_mcp_unsupported",
                    "仅绑定智能体会话的成员支持 MCP 目录",
                ),
            };
            return Err(AppError::new(err, rid.to_string()));
        }
    };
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
        hosting_mode: member.hosting_mode,
        session,
    })
}

pub(super) async fn remember_runtime_from_storage(state: &AppState, session_id: &str) {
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

pub(super) async fn resolve_new_session_model_and_effort(
    state: &AppState,
    runtime: AgentRuntime,
    requested_model: Option<&str>,
    requested_effort: Option<&str>,
    rid: &str,
) -> Result<(String, Option<String>), AppError> {
    let explicit_model = match requested_model {
        None => None,
        Some(raw) => {
            if raw.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid.to_string(),
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 200 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Model cannot be blank"),
                    rid.to_string(),
                ));
            }
            Some(trimmed.to_string())
        }
    };
    let explicit_effort = match requested_effort {
        None => None,
        Some(raw) => {
            if raw.contains('\0') || raw.trim().is_empty() || raw.trim().chars().count() > 64 {
                return Err(AppError::new(
                    DomainError::invalid_input(
                        "validation_error",
                        "Reasoning effort cannot be blank",
                    ),
                    rid.to_string(),
                ));
            }
            Some(raw.trim().to_string())
        }
    };

    if let (Some(model), Some(effort)) = (explicit_model.as_ref(), explicit_effort.as_ref()) {
        return Ok((model.clone(), Some(effort.clone())));
    }

    let prefs = state.preferences.load().ok();
    let agent_prefs = prefs
        .as_ref()
        .and_then(|p| conflua_domain::preferences::agent_prefs_for(p, runtime.as_str()));

    let options = if explicit_model.is_none() {
        let val = state
            .runtime_adapter
            .list_session_models(runtime.as_str(), false)
            .await
            .map_err(|e| AppError::new(e, rid.to_string()))?;
        val.as_array().cloned().unwrap_or_default()
    } else {
        state
            .runtime_adapter
            .list_session_models(runtime.as_str(), true)
            .await
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    };

    let model = match explicit_model {
        Some(m) => m,
        None => {
            let selectable_ids: Vec<String> = options
                .iter()
                .filter_map(|item| {
                    item.get("model")
                        .or_else(|| item.get("id"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                })
                .collect();
            let resolved = conflua_domain::preferences::resolve_effective_default_model(
                &selectable_ids,
                agent_prefs.and_then(|a| a.default_model.as_deref()),
            )
            .map(ToOwned::to_owned);
            match resolved {
                Some(m) => m,
                None => {
                    return Err(AppError::new(
                        DomainError::invalid_input(
                            "validation_error",
                            "当前智能体没有可用模型，请在设置页检查模型配置或显式传入 model",
                        ),
                        rid.to_string(),
                    ));
                }
            }
        }
    };

    let effort = match explicit_effort {
        Some(e) => Some(e),
        None => {
            let configured = agent_prefs
                .and_then(|a| a.model_reasoning_efforts.as_ref())
                .and_then(|map| map.get(&model))
                .map(String::as_str);
            let opt = options.iter().find(|item| {
                item.get("model")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    == Some(model.as_str())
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
                let upstream_default = opt.get("defaultReasoningEffort").and_then(Value::as_str);
                if !supported.is_empty() {
                    conflua_domain::preferences::resolve_effective_reasoning_effort(
                        &supported,
                        upstream_default,
                        configured,
                    )
                } else {
                    None
                }
            } else {
                configured.map(ToOwned::to_owned)
            }
        }
    };

    Ok((model, effort))
}

async fn sync_session_model_in_storage(
    state: &AppState,
    resolved: &ResolvedMemberSession,
    catalog: &serde_json::Value,
) {
    let current_model = catalog
        .get("currentModel")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let current_effort = catalog
        .get("currentReasoningEffort")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let clear_effort_for_non_reasoning_model = current_model.is_some()
        && current_effort.is_none()
        && catalog
            .get("currentModelReasoningEfforts")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty);
    let effort_update = if current_effort.is_some() {
        Some(current_effort)
    } else if clear_effort_for_non_reasoning_model {
        Some(None)
    } else {
        None
    };
    if current_model.is_none() && effort_update.is_none() {
        return;
    }
    if let Err(err) = state
        .storage
        .update_session_model_atomic(
            &resolved.room_id,
            &resolved.session_id,
            current_model,
            effort_update,
            Utc::now(),
        )
        .await
    {
        tracing::warn!(
            room_id = %resolved.room_id,
            session_id = %resolved.session_id,
            error = %err,
            "failed to sync session model into storage"
        );
    }
}

async fn member_interrupt(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(
        &state,
        &channel_id,
        &member_id,
        &rid,
        true,
        Some(("member_interrupt_unsupported", "该成员不支持打断")),
    )
    .await?;
    if resolved.hosting_mode == HostingMode::External {
        return Err(AppError::new(
            DomainError::conflict(
                "external_member_operation_unsupported",
                "外部会话成员由外部终端管理，不支持打断操作",
            ),
            rid,
        ));
    }
    let res = state
        .runtime_adapter
        .interrupt_session(&resolved.session_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let status = match res.get("status").and_then(Value::as_str) {
        Some("interrupted") => "interrupted",
        _ => "not_running",
    };
    let turn_id = res.get("turnId").cloned().unwrap_or(Value::Null);
    Ok(Json(json!({
        "status": status,
        "turnId": turn_id,
    }))
    .into_response())
}

async fn member_resume(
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
    if member.hosting_mode == HostingMode::External {
        return Err(AppError::new(
            DomainError::conflict(
                "external_member_operation_unsupported",
                "外部会话成员由外部终端管理，不支持托管恢复",
            )
            .with_extra("outcome", json!("rejected"))
            .with_extra("phase", json!("resolve_member")),
            rid,
        ));
    }
    let sid = match (&member.kind, member.session_id.as_deref()) {
        (MemberKind::Agent, Some(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => {
            return Err(AppError::new(
                DomainError::conflict("member_resume_unsupported", "该成员不支持恢复会话")
                    .with_extra("outcome", json!("rejected"))
                    .with_extra("phase", json!("resolve_member")),
                rid,
            ));
        }
    };
    let cwd = if ch.working_path.is_empty() {
        state
            .storage
            .get_room(&ch.room_id)
            .await
            .map(|r| r.workspace_path)
            .unwrap_or_default()
    } else {
        ch.working_path.clone()
    };
    let stored_session = state
        .storage
        .find_session(&ch.room_id, &sid)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let runtime = stored_session
        .as_ref()
        .map(|s| s.runtime.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("codex")
        .to_string();
    state
        .runtime_adapter
        .remember_session_runtime(&sid, &runtime);

    let _session_lock = state.session_guard.lock(&sid).await;

    let managed_live = state
        .runtime_adapter
        .active_managed_session_ids()
        .await
        .unwrap_or_default()
        .iter()
        .any(|active| active.eq_ignore_ascii_case(&sid));
    if !managed_live && state.external_sessions.is_recently_active(&sid) {
        return Err(AppError::new(
            DomainError::conflict(
                "external_session_active",
                "该会话近期在外部终端活跃，已阻止自动拉起以避免进程冲突；建议切换为外部会话模式或关闭外部终端后再试",
            )
            .with_extra("outcome", json!("rejected"))
            .with_extra("phase", json!("external_collision_guard"))
            .with_extra("sessionId", json!(sid)),
            rid,
        ));
    }

    let stored_effort = stored_session
        .as_ref()
        .and_then(|s| s.reasoning_effort.as_deref());
    let res = state
        .runtime_adapter
        .resume_session_with_effort(&sid, &cwd, stored_effort)
        .await
        .map_err(|mut e| {
            if !e.extra.contains_key("sessionId") {
                e = e.with_extra("sessionId", json!(sid));
            }
            if !e.extra.contains_key("phase") {
                e = e.with_extra("phase", json!("driver_resume"));
            }
            if !e.extra.contains_key("outcome") {
                let default_outcome = if e.kind == DomainErrorKind::Conflict {
                    "rejected"
                } else {
                    "unknown"
                };
                e = e.with_extra("outcome", json!(default_outcome));
            }
            if e.kind == DomainErrorKind::Unavailable && !e.extra.contains_key("recovery") {
                e = e.with_extra("recovery", json!("refresh_session"));
            }
            AppError::new(e, rid.clone())
        })?;

    let status = res.get("status").and_then(Value::as_str).unwrap_or("idle");
    let presence = match presence_from_session_status(status, false) {
        Presence::Unknown => Presence::Available,
        other => other,
    };
    // Never overwrite an existing DB session title with a bare UUID placeholder.
    let resumed_name = res
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(&sid));
    let resumed_model = res
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resumed_effort = res
        .get("reasoningEffort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let effective_runtime = res
        .get("runtime")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&runtime);
    let activity = session_activity_for(effective_runtime, presence);
    let refreshed = state
        .storage
        .update_member_and_session_presence_for_resume_atomic(
            &ch.room_id,
            &ch.id,
            &member_id,
            &sid,
            presence,
            &activity,
            effective_runtime,
            resumed_name,
            resumed_model,
            resumed_effort,
            Utc::now(),
        )
        .await
        .map_err(|e| {
            if e.code == "session_binding_changed" {
                AppError::new(
                    DomainError::conflict(
                        "session_binding_changed",
                        "原会话可能已恢复，但成员会话已变化，请刷新后核查",
                    )
                    .with_extra("outcome", json!("partial"))
                    .with_extra("phase", json!("binding_check"))
                    .with_extra("sessionId", json!(sid))
                    .with_extra("recovery", json!("refresh_session")),
                    rid.clone(),
                )
            } else {
                AppError::new(
                    DomainError::unavailable(
                        "session_resume_unknown",
                        "原会话已恢复，但保存成员观测状态失败，请刷新同步状态",
                    )
                    .with_extra("outcome", json!("partial"))
                    .with_extra("phase", json!("observation_save"))
                    .with_extra("sessionId", json!(sid))
                    .with_extra("recovery", json!("refresh_session")),
                    rid.clone(),
                )
            }
        })?;
    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(changed_member_json(&refreshed, None, metadata, None)).into_response())
}

async fn member_close_session(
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
    if member.hosting_mode == HostingMode::External {
        return Err(AppError::new(
            DomainError::conflict(
                "external_member_operation_unsupported",
                "外部会话成员由外部终端管理，不支持关闭会话",
            ),
            rid,
        ));
    }
    let sid = match (&member.kind, member.session_id.as_deref()) {
        (MemberKind::Agent, Some(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => {
            return Err(AppError::new(
                DomainError::conflict("member_close_session_unsupported", "该成员不支持关闭会话"),
                rid,
            ));
        }
    };
    if member.presence == Presence::Busy {
        return Err(AppError::new(
            DomainError::conflict("member_busy", "该成员正在忙碌，请先打断再关闭会话"),
            rid,
        ));
    }
    let stored_session = state
        .storage
        .find_session(&ch.room_id, &sid)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let runtime = stored_session
        .as_ref()
        .map(|s| s.runtime.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("codex")
        .to_string();
    state
        .runtime_adapter
        .remember_session_runtime(&sid, &runtime);

    let _session_lock = state.session_guard.lock(&sid).await;

    if let Err(err) = state.runtime_adapter.close_session(&sid).await {
        return Ok(session_close_error_response(&sid, err, &rid));
    }

    let now = Utc::now();
    let activity = session_activity_for(&runtime, Presence::Offline);
    let refreshed = match state
        .storage
        .update_member_and_session_presence_atomic(
            &ch.room_id,
            &ch.id,
            &member_id,
            &sid,
            Presence::Offline,
            &activity,
            &runtime,
            None,
            None,
            None,
            now,
        )
        .await
    {
        Ok(m) => m,
        Err(err) if err.code == "member_not_found" => {
            let _ = state.storage.mark_session_offline_globally(&sid, now).await;
            let mut fallback = member;
            fallback.presence = Presence::Offline;
            fallback.activity = activity;
            fallback.activity_source = runtime;
            fallback.observed_at = Some(now);
            fallback
        }
        Err(err) => return Err(AppError::new(err, rid)),
    };
    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(changed_member_json(&refreshed, None, metadata, None)).into_response())
}

async fn member_get_models(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(
        &state,
        &channel_id,
        &member_id,
        &rid,
        true,
        Some(("member_model_unsupported", "该成员不支持模型切换")),
    )
    .await?;
    if resolved.hosting_mode == HostingMode::External {
        return Err(AppError::new(
            DomainError::conflict(
                "external_member_operation_unsupported",
                "外部会话成员由外部终端管理，不支持查询或切换模型",
            ),
            rid,
        ));
    }
    let res = state
        .runtime_adapter
        .member_model_catalog_with_effort(
            &resolved.runtime,
            &resolved.session_id,
            &resolved.cwd,
            resolved.session.as_ref().and_then(|s| s.model.as_deref()),
            resolved.session.as_ref().map(|s| s.provider.as_str()),
            resolved
                .session
                .as_ref()
                .and_then(|s| s.reasoning_effort.as_deref()),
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
    if let Ok(ch) = state.storage.get_channel(&channel_id).await {
        ch.require_active()
            .map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let raw_sid = body.session_id.as_deref().ok_or_else(|| {
        AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid.clone(),
        )
    })?;
    if raw_sid.contains('\0') || body.model.contains('\0') {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let expected_sid = raw_sid.trim();
    if expected_sid.is_empty() || expected_sid.chars().count() > 128 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let model = body.model.trim();
    if model.is_empty() || model.chars().count() > 256 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let effort = match body.reasoning_effort.as_deref() {
        Some(raw) => {
            if raw.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 64 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            Some(trimmed)
        }
        None => None,
    };

    let resolved = resolve_member_session(
        &state,
        &channel_id,
        &member_id,
        &rid,
        true,
        Some(("member_model_unsupported", "该成员不支持模型切换")),
    )
    .await?;
    if resolved.hosting_mode == HostingMode::External {
        return Err(AppError::new(
            DomainError::conflict(
                "external_member_operation_unsupported",
                "外部会话成员由外部终端管理，不支持查询或切换模型",
            ),
            rid,
        ));
    }
    if !expected_sid.eq_ignore_ascii_case(&resolved.session_id) {
        return Err(AppError::new(
            DomainError::conflict("session_binding_changed", "成员会话已变化，请重新选择"),
            rid,
        ));
    }
    let res = state
        .runtime_adapter
        .update_member_model(
            &resolved.runtime,
            &resolved.session_id,
            &resolved.cwd,
            Some(model),
            effort,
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
    let resolved =
        resolve_member_session(&state, &channel_id, &member_id, &rid, false, None).await?;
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
    if body.runtime.contains('\0') || body.working_path.contains('\0') {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    let runtime = parse_strict_runtime(&body.runtime).map_err(|e| AppError::new(e, rid.clone()))?;
    let raw_cwd = body.working_path.trim();
    if raw_cwd.is_empty() || raw_cwd.chars().count() > 500 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Working path cannot be blank"),
            rid,
        ));
    }
    let normalized_cwd =
        normalize_absolute_workspace_path(raw_cwd).map_err(|e| AppError::new(e, rid.clone()))?;
    let (model, effort) = resolve_new_session_model_and_effort(
        &state,
        runtime,
        body.model.as_deref(),
        body.reasoning_effort.as_deref(),
        &rid,
    )
    .await?;
    let created = state
        .runtime_adapter
        .create_session(
            runtime.as_str(),
            &normalized_cwd,
            Some(&model),
            effort.as_deref(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;

    let id = created
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let rt_str = created
        .get("runtime")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(runtime.as_str());
    let provider = created
        .get("provider")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(rt_str);
    let name = created
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let status = created
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("idle");
    let archived = created
        .get("archived")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let returned_model = created.get("model").cloned().unwrap_or(Value::Null);
    let returned_effort = created
        .get("reasoningEffort")
        .cloned()
        .unwrap_or(Value::Null);
    let returned_cwd = created.get("cwd").cloned().unwrap_or(Value::Null);

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "provider": provider,
            "runtime": rt_str,
            "name": name,
            "status": status,
            "archived": archived,
            "model": returned_model,
            "reasoningEffort": returned_effort,
            "cwd": returned_cwd,
            "requestedModel": model,
            "usable": Value::Null,
            "canRename": rt_str == "codex",
        })),
    )
        .into_response())
}

fn normalize_patch_session_name(raw: &str, max_length: usize) -> Result<String, DomainError> {
    if raw.contains('\0') {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    let normalized = raw.trim();
    if normalized.is_empty() {
        return Err(DomainError::invalid_input(
            "unprocessable_entity",
            "会话名称不能为空",
        ));
    }
    if normalized.chars().count() > max_length {
        return Err(DomainError::invalid_input(
            "session_name_too_long",
            format!("会话名称不能超过 {max_length} 个字符"),
        ));
    }
    Ok(normalized.to_string())
}

async fn patch_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<RenameSessionBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let session_id =
        canonical_session_id(&session_id).map_err(|e| AppError::new(e, rid.clone()))?;
    let new_name = normalize_patch_session_name(&body.name, state.config.session_name_max_length)
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let _session_lock = state.session_guard.lock(&session_id).await;

    if let Some(in_mem_rt) = state.runtime_adapter.resolve_session_runtime(&session_id) {
        if !in_mem_rt.eq_ignore_ascii_case("codex") {
            return Ok(json_error_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "code": "session_rename_unsupported",
                    "error": "当前智能体运行时不支持修改会话名称",
                    "requestId": rid,
                }),
                &rid,
            ));
        }
    }
    let stored = state
        .storage
        .find_session_globally(&session_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(ref rec) = stored {
        let rt = rec.session.runtime.trim().to_ascii_lowercase();
        if !rt.is_empty() && rt != "codex" {
            return Ok(json_error_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "code": "session_rename_unsupported",
                    "error": "当前智能体运行时不支持修改会话名称",
                    "requestId": rid,
                }),
                &rid,
            ));
        }
    }

    match rename_codex_session_rpc(&state, &session_id, &new_name).await {
        Ok(snapshot) => {
            let provider = snapshot
                .provider
                .or_else(|| stored.as_ref().map(|r| r.session.provider.clone()))
                .unwrap_or_else(|| "codex".to_string());
            let model = snapshot
                .model
                .or_else(|| stored.as_ref().and_then(|r| r.session.model.clone()));
            let cwd = snapshot
                .cwd
                .or_else(|| stored.as_ref().map(|r| r.workspace_path.clone()));
            Ok(Json(json!({
                "id": snapshot.id,
                "provider": provider,
                "runtime": "codex",
                "name": snapshot.name,
                "status": snapshot.status,
                "archived": snapshot.archived,
                "model": model,
                "reasoningEffort": snapshot.reasoning_effort,
                "cwd": cwd,
                "usable": snapshot.usable,
                "canRename": true,
            }))
            .into_response())
        }
        Err(rename_err) => Ok(json_error_response(
            rename_err.status(),
            json!({
                "code": rename_err.code(),
                "error": rename_err.direct_message(),
                "requestId": rid,
            }),
            &rid,
        )),
    }
}

async fn list_session_candidates(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    QueryParams(query): QueryParams<RuntimeQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let runtime_enum =
        parse_strict_runtime(&query.runtime).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut cwd = ch.working_path.clone();
    if cwd.is_empty() {
        let room = state
            .storage
            .get_room(&ch.room_id)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        cwd = room.workspace_path;
    }
    let observed_at = Utc::now();
    let observed_at_iso = observed_at.to_rfc3339();
    let raw_sessions = state
        .runtime_adapter
        .list_sessions(runtime_enum.as_str(), &cwd)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let items = raw_sessions.as_array().cloned().unwrap_or_default();

    // Refresh presence/activity/name/model observations for active members in this channel
    // bound to discovered sessions of the requested runtime (matching Python record_observations).
    let current_members = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    for m in &current_members {
        if m.kind != MemberKind::Agent {
            continue;
        }
        let Some(ref bound_sid) = m.session_id else {
            continue;
        };
        if let Some(item) = items.iter().find(|it| {
            it.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| id.eq_ignore_ascii_case(bound_sid))
        }) {
            let status = item.get("status").and_then(Value::as_str).unwrap_or("idle");
            let archived = item
                .get("archived")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let presence = presence_from_session_status(status, archived);
            let activity = if archived {
                "会话已归档；请在原会话客户端恢复后刷新".to_string()
            } else if status == "error" {
                "会话状态异常；请检查原会话后刷新".to_string()
            } else if presence == Presence::Unknown {
                if runtime_enum == AgentRuntime::Codex {
                    "未接入当前消息通道，可能未运行或在独立实例中运行；请使用共享 daemon 打开此会话后刷新"
                        .to_string()
                } else {
                    "托管会话当前不可用，请检查 CLI 配置后刷新".to_string()
                }
            } else {
                session_activity_for(runtime_enum.as_str(), presence)
            };
            let obs_name = item
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(bound_sid));
            let obs_model = item
                .get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let obs_effort = item
                .get("reasoningEffort")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if m.presence != presence
                || m.activity != activity
                || obs_name.is_some()
                || obs_model.is_some()
                || obs_effort.is_some()
            {
                let _ = state
                    .storage
                    .update_member_and_session_presence_atomic(
                        &ch.room_id,
                        &ch.id,
                        &m.id,
                        bound_sid,
                        presence,
                        &activity,
                        runtime_enum.as_str(),
                        obs_name,
                        obs_model,
                        obs_effort,
                        observed_at,
                    )
                    .await;
            }
        }
    }

    let mut room_channels = state
        .storage
        .list_channels(&ch.room_id, Some("active"))
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    room_channels.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut channel_members: Vec<(Channel, Vec<Member>)> = Vec::with_capacity(room_channels.len());
    for c in room_channels {
        let members = if c.id == ch.id {
            current_members.clone()
        } else {
            state
                .storage
                .list_members(&ch.room_id, &c.id, false)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?
        };
        channel_members.push((c, members));
    }

    let mut candidates = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned)
        else {
            continue;
        };
        let archived = item
            .get("archived")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if archived {
            continue;
        }
        let runtime = item
            .get("runtime")
            .and_then(|v| v.as_str())
            .unwrap_or(runtime_enum.as_str())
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
        let model = item
            .get("model")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let item_cwd = item.get("cwd").cloned().unwrap_or(serde_json::Value::Null);
        if let Some(candidate_cwd) = item_cwd.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            if !cwd.trim().is_empty() && !workspace_paths_match(candidate_cwd, &cwd).await {
                continue;
            }
        }

        let usable = matches!(status.as_str(), "idle" | "active" | "offline");
        let presence = if !usable {
            "unknown"
        } else if status == "offline" {
            "offline"
        } else if status == "active" {
            "busy"
        } else {
            "available"
        };
        let (unavailable_reason, unavailable_reason_code): (Option<&str>, Option<&str>) = if status
            == "error"
        {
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
        for (channel, members) in &channel_members {
            if let Some(m) = members.iter().find(|m| {
                m.deleted_at.is_none()
                    && m.session_id
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&id))
            }) {
                if channel.id == ch.id && member_id.is_none() {
                    member_id = Some(m.id.clone());
                }
                joined_channels.push(json!({
                    "id": channel.id,
                    "name": channel.name,
                    "isDefault": channel.is_default,
                    "workspaceKind": channel.workspace_kind,
                }));
            }
        }

        candidates.push(json!({
            "id": id,
            "name": name,
            "provider": provider,
            "runtime": runtime,
            "model": model,
            "presence": presence,
            "observedAt": observed_at_iso,
            "canRename": runtime == "codex",
            "archived": false,
            "memberId": member_id,
            "joinedChannels": joined_channels,
            "usable": usable,
            "unavailableReason": unavailable_reason,
            "unavailableReasonCode": unavailable_reason_code,
        }));
    }
    Ok(Json(candidates).into_response())
}

fn build_session_snapshot_from_runtime(
    requested_id: &str,
    requested_runtime: Option<&str>,
    item: &Value,
) -> Value {
    let id = item
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(requested_id);
    let runtime = item
        .get("runtime")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or(requested_runtime)
        .unwrap_or("codex");
    let provider = item
        .get("provider")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(runtime);
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(id);
    let status = item
        .get("status")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("idle");
    let archived = item
        .get("archived")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let model = item.get("model").cloned().unwrap_or(Value::Null);
    let reasoning_effort = item.get("reasoningEffort").cloned().unwrap_or(Value::Null);
    let cwd = item.get("cwd").cloned().unwrap_or(Value::Null);
    let usable = item
        .get("usable")
        .and_then(Value::as_bool)
        .unwrap_or(!archived && matches!(status, "idle" | "active" | "offline"));
    let presence = item
        .get("presence")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(if !usable {
            "unknown"
        } else if status == "offline" {
            "offline"
        } else if status == "active" {
            "busy"
        } else {
            "available"
        });
    let observed_at = item
        .get("observedAt")
        .or_else(|| item.get("updatedAt"))
        .cloned()
        .unwrap_or(Value::Null);
    let can_rename = item
        .get("canRename")
        .and_then(Value::as_bool)
        .unwrap_or(runtime == "codex");

    json!({
        "id": id,
        "provider": provider,
        "runtime": runtime,
        "name": name,
        "status": status,
        "archived": archived,
        "model": model,
        "reasoningEffort": reasoning_effort,
        "cwd": cwd,
        "presence": presence,
        "observedAt": observed_at,
        "usable": usable,
        "canRename": can_rename,
    })
}

async fn get_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    QueryParams(query): QueryParams<GetSessionQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let session_id =
        canonical_session_id(&session_id).map_err(|e| AppError::new(e, rid.clone()))?;
    let requested_runtime = match query.runtime.as_deref() {
        Some(raw) => {
            if raw.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            Some(parse_strict_runtime(raw).map_err(|e| AppError::new(e, rid.clone()))?)
        }
        None => None,
    };

    let stored = state
        .storage
        .find_session_globally(&session_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if requested_runtime.is_none() {
        if let Some(ref rec) = stored {
            let rt = rec.session.runtime.trim();
            if !rt.is_empty() {
                state
                    .runtime_adapter
                    .remember_session_runtime(&session_id, rt);
            }
        }
    }

    let live = state
        .runtime_adapter
        .find_session(&session_id, requested_runtime.map(AgentRuntime::as_str))
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(item) = live {
        return Ok(Json(build_session_snapshot_from_runtime(
            &session_id,
            requested_runtime.map(AgentRuntime::as_str),
            &item,
        ))
        .into_response());
    }

    if let Some(rec) = stored {
        let effective_rt = if rec.session.runtime.trim().is_empty() {
            "codex"
        } else {
            rec.session.runtime.trim()
        };
        let runtime_matches =
            requested_runtime.is_none_or(|rt| effective_rt.eq_ignore_ascii_case(rt.as_str()));
        if runtime_matches {
            let status = match rec.session.presence {
                Presence::Busy => "active",
                Presence::Available => "idle",
                Presence::Offline => "offline",
                Presence::Unknown => "unavailable",
            };
            return Ok(Json(json!({
                "id": rec.session.id,
                "provider": rec.session.provider,
                "runtime": effective_rt,
                "name": rec.session.name,
                "status": status,
                "archived": false,
                "model": rec.session.model,
                "reasoningEffort": Value::Null,
                "cwd": rec.workspace_path,
                "presence": rec.session.presence,
                "observedAt": rec.session.observed_at,
                "usable": status != "unavailable",
                "canRename": rec.session.can_rename,
            }))
            .into_response());
        }
    }

    Err(AppError::new(
        DomainError::not_found("session_not_found", "会话不存在或无法查询"),
        rid,
    ))
}

async fn session_models(
    State(state): State<AppState>,
    QueryParams(query): QueryParams<SessionModelsQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let runtime =
        parse_strict_runtime(&query.runtime).map_err(|e| AppError::new(e, rid.clone()))?;
    let models = state
        .runtime_adapter
        .list_session_models(runtime.as_str(), query.all)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(models).into_response())
}

async fn session_close(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    uri: Uri,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if uri.query().is_some_and(|q| !q.is_empty()) {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "关闭会话不接受查询参数"),
            rid,
        ));
    }
    let session_id =
        canonical_session_id(&session_id).map_err(|e| AppError::new(e, rid.clone()))?;
    let _session_lock = state.session_guard.lock(&session_id).await;

    let bindings = state
        .storage
        .list_active_session_bindings(&session_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if !bindings.is_empty() {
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
                "outcome": "rejected",
                "sessionId": session_id,
                "bindings": serialized_bindings,
            }),
            &rid,
        ));
    }

    remember_runtime_from_storage(&state, &session_id).await;
    let status_label = match state.runtime_adapter.close_session(&session_id).await {
        Ok(_) => "closed",
        Err(err) if is_session_not_found_error(&err) => "not_found",
        Err(err) => {
            return Ok(session_close_error_response(&session_id, err, &rid));
        }
    };
    let _ = state
        .storage
        .mark_session_offline_globally(&session_id, Utc::now())
        .await;
    Ok(Json(json!({
        "sessionId": session_id,
        "status": status_label,
    }))
    .into_response())
}

async fn session_bindings(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let session_id =
        canonical_session_id(&session_id).map_err(|e| AppError::new(e, rid.clone()))?;
    let bindings: Vec<Value> = state
        .storage
        .list_active_session_bindings(&session_id)
        .await
        .map_err(|e| AppError::new(e, rid))?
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
    Ok(Json(bindings).into_response())
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use chrono::Duration;
    use conflua_domain::domain_error::DomainError;
    use conflua_domain::models::{
        Channel, ChannelStatus, Member, MemberKind, Presence, Room, Session, WorkspaceKind,
    };
    use conflua_storage::migrations::migrate_sqlite;
    use conflua_storage::pool::{open_sqlite_pool, DbPool};
    use conflua_storage::Storage;
    use serde_json::{json, Value};
    use tempfile::tempdir;
    use tower::ServiceExt;

    use crate::ports::{BoxFuture, NoopRuntimeAdapterPort, RuntimeAdapterPort};
    use crate::state::{AppConfig, AppState};

    struct A3MockAdapter {
        sessions_list: Mutex<Vec<Value>>,
        known_runtime: Mutex<Option<String>>,
        resume_err: Mutex<Option<DomainError>>,
        close_err: Mutex<Option<DomainError>>,
        unbind_during_resume: Mutex<Option<(Storage, String, String, String)>>,
    }

    impl Default for A3MockAdapter {
        fn default() -> Self {
            Self {
                sessions_list: Mutex::new(Vec::new()),
                known_runtime: Mutex::new(None),
                resume_err: Mutex::new(None),
                close_err: Mutex::new(None),
                unbind_during_resume: Mutex::new(None),
            }
        }
    }

    impl RuntimeAdapterPort for A3MockAdapter {
        fn list_models<'a>(
            &'a self,
            runtime: &'a str,
            session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_models(runtime, session_id)
        }

        fn list_sessions<'a>(
            &'a self,
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let items = self.sessions_list.lock().unwrap().clone();
            Box::pin(async move { Ok(Value::Array(items)) })
        }

        fn find_session<'a>(
            &'a self,
            _session_id: &'a str,
            _runtime: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_session_models<'a>(
            &'a self,
            _runtime: &'a str,
            _all: bool,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async move { Ok(json!([{ "id": "gpt-5.4", "displayName": "GPT 5.4" }])) })
        }

        fn create_session<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
            model: Option<&'a str>,
            reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let rt = runtime.to_string();
            let cwd_s = cwd.to_string();
            let m = model.map(ToOwned::to_owned);
            let e = reasoning_effort.map(ToOwned::to_owned);
            Box::pin(async move {
                Ok(json!({
                    "id": "01960000-0000-7000-8000-0000000000aa",
                    "provider": "openai",
                    "runtime": rt,
                    "name": "Created",
                    "status": "idle",
                    "archived": false,
                    "model": m,
                    "reasoningEffort": e,
                    "cwd": cwd_s,
                    "updatedAt": "2026-12-30T00:00:00Z",
                    "extra": { "shouldBeStripped": true },
                }))
            })
        }

        fn resolve_session_runtime(&self, _session_id: &str) -> Option<String> {
            self.known_runtime.lock().unwrap().clone()
        }

        fn resume_session<'a>(
            &'a self,
            session_id: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            let err_opt = self.resume_err.lock().unwrap().clone();
            let unbind_opt = self.unbind_during_resume.lock().unwrap().take();
            Box::pin(async move {
                if let Some((storage, room_id, channel_id, member_id)) = unbind_opt {
                    let mut m = storage
                        .find_member(&room_id, &channel_id, &member_id)
                        .await
                        .unwrap()
                        .unwrap();
                    m.session_id = None;
                    storage
                        .update_member(&room_id, &channel_id, &m)
                        .await
                        .unwrap();
                }
                if let Some(err) = err_opt {
                    return Err(err);
                }
                Ok(json!({
                    "id": sid,
                    "runtime": "codex",
                    "name": sid,
                    "status": "idle",
                    "archived": false,
                    "model": "gpt-5.4",
                }))
            })
        }

        fn interrupt_session<'a>(
            &'a self,
            _session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            Box::pin(async move { Ok(json!({ "status": "not_running", "turnId": Value::Null })) })
        }

        fn close_session<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            let err_opt = self.close_err.lock().unwrap().clone();
            Box::pin(async move {
                if let Some(err) = err_opt {
                    return Err(err);
                }
                Ok(json!({ "sessionId": sid, "status": "closed" }))
            })
        }

        fn update_session_model<'a>(
            &'a self,
            session_id: &'a str,
            model: Option<&'a str>,
            reasoning_effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let sid = session_id.to_string();
            let m = model.map(ToOwned::to_owned);
            let e = reasoning_effort.map(ToOwned::to_owned);
            Box::pin(async move {
                Ok(json!({
                    "sessionId": sid,
                    "currentModel": m,
                    "currentReasoningEffort": e,
                    "models": [],
                }))
            })
        }

        fn list_member_mcp<'a>(
            &'a self,
            session_id: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_member_mcp(session_id)
        }

        fn list_channel_skills<'a>(
            &'a self,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_channel_skills(cwd)
        }

        fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
            NoopRuntimeAdapterPort.apply_codex_proxy()
        }
    }

    async fn req_json(
        app: &axum::Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
        extra_header: Option<(&str, &str)>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some((k, v)) = extra_header {
            builder = builder.header(k, v);
        }
        let req = match body {
            Some(v) => builder
                .header("content-type", "application/json")
                .body(Body::from(v.to_string()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        };
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let parsed = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, parsed)
    }

    #[tokio::test]
    async fn a3_sessions_and_member_controls_contract_parity() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("a3_sessions.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = chrono::Utc::now();
        let ws = dir.path().to_string_lossy().to_string();
        let sid = "01960000-0000-7000-8000-000000000001";
        let offline_sid = "01960000-0000-7000-8000-000000000002";
        let archived_sid = "01960000-0000-7000-8000-000000000003";

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: ws.clone(),
                raw_workspace_path: ws.clone(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
        // Insert non-default channel with EARLIER timestamp to verify is_default DESC sort beats created_at ASC
        storage
            .insert_channel(&Channel {
                id: "c_beta".into(),
                room_id: "r1".into(),
                name: "beta".into(),
                description: String::new(),
                working_path: ws.clone(),
                is_default: false,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now - Duration::seconds(60)),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c_def".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: ws.clone(),
                is_default: true,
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
            .insert_channel(&Channel {
                id: "c_arch".into(),
                room_id: "r1".into(),
                name: "arch".into(),
                description: String::new(),
                working_path: ws.clone(),
                is_default: false,
                status: ChannelStatus::Archived,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: Some(now),
            })
            .await
            .unwrap();

        storage
            .upsert_session(
                "r1",
                &Session {
                    id: sid.into(),
                    name: "Original Title".into(),
                    provider: "openai".into(),
                    runtime: "codex".into(),
                    model: Some("gpt-5.4".into()),
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        for (cid, mid, kind, bound_sid) in [
            ("c_def", "m_human", MemberKind::Human, None),
            ("c_def", "m_bound", MemberKind::Agent, Some(sid)),
            ("c_beta", "m_beta", MemberKind::Agent, Some(sid)),
        ] {
            storage
                .insert_member(
                    "r1",
                    cid,
                    &Member {
                        id: mid.into(),
                        kind,
                        session_id: bound_sid.map(ToOwned::to_owned),
                        group_id: None,
                        name: mid.into(),
                        initials: "M".into(),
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

        let adapter = Arc::new(A3MockAdapter::default());
        *adapter.sessions_list.lock().unwrap() = vec![
            json!({
                "id": sid,
                "provider": "openai",
                "runtime": "codex",
                "name": "Live Title",
                "status": "idle",
                "archived": false,
                "model": "gpt-5.4",
                "cwd": ws,
            }),
            json!({
                "id": offline_sid,
                "provider": "claude",
                "runtime": "claude",
                "name": "Offline Claude",
                "status": "offline",
                "archived": false,
                "model": "claude-sonnet",
                "cwd": ws,
            }),
            json!({
                "id": archived_sid,
                "provider": "openai",
                "runtime": "codex",
                "name": "Archived Should Filter",
                "status": "idle",
                "archived": true,
                "model": "gpt-5.4",
                "cwd": ws,
            }),
        ];

        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap()
        .with_runtime_adapter(adapter.clone());
        let app = crate::build_app(state);

        // P0-01 & P1-01: POST /api/session 12-field CreatedSession, missing model, relative cwd
        let (st, created) = req_json(
            &app,
            "POST",
            "/api/session",
            Some(json!({
                "runtime": "codex",
                "cwd": ws,
                "model": "gpt-5.4",
                "reasoning_effort": "medium",
            })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let obj = created.as_object().unwrap();
        assert_eq!(
            obj.len(),
            12,
            "CreatedSession must have exactly 12 fields: {created}"
        );
        assert_eq!(created["requestedModel"], "gpt-5.4");
        assert!(created["usable"].is_null());
        assert_eq!(created["canRename"], true);
        assert!(obj.get("updatedAt").is_none());
        assert!(obj.get("extra").is_none());

        // Single selectable model auto-selects default model when `model` is omitted (D05).
        let (st, auto_created) = req_json(
            &app,
            "POST",
            "/api/session",
            Some(json!({ "runtime": "codex", "cwd": ws })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(auto_created["requestedModel"], "gpt-5.4");

        // Explicit blank `model` is still rejected with 422 validation_error.
        let (st, err) = req_json(
            &app,
            "POST",
            "/api/session",
            Some(json!({ "runtime": "codex", "cwd": ws, "model": "   " })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) = req_json(
            &app,
            "POST",
            "/api/session",
            Some(json!({ "runtime": "codex", "cwd": "rel/path", "model": "gpt-5.4" })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "workspace_path_not_absolute");

        // P1-02 & P1-04: canonical UUID & query param validation
        let (st, err) = req_json(&app, "GET", "/api/session/NOT-A-UUID", None, None).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "session_id_invalid");

        let (st, err) = req_json(&app, "GET", "/api/session/models?all=nope", None, None).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // P1-05: PATCH /api/session/{sid} non-Codex in-memory -> 400 session_rename_unsupported
        *adapter.known_runtime.lock().unwrap() = Some("claude".into());
        let (st, err) = req_json(
            &app,
            "PATCH",
            &format!("/api/session/{offline_sid}"),
            Some(json!({ "name": "New Name" })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert_eq!(err["code"], "session_rename_unsupported");
        *adapter.known_runtime.lock().unwrap() = None;

        // Blank session name -> 422 unprocessable_entity
        let (st, err) = req_json(
            &app,
            "PATCH",
            &format!("/api/session/{sid}"),
            Some(json!({ "name": "   " })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "unprocessable_entity");

        // P0-02 & P0-03 & P1-07: GET /api/channel/{id}/session
        let (st, cands) = req_json(
            &app,
            "GET",
            "/api/channel/c_def/session?runtime=codex",
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let arr = cands.as_array().unwrap();
        assert_eq!(
            arr.len(),
            2,
            "archived session must be filtered out: {cands}"
        );
        let c0 = arr.iter().find(|v| v["id"] == sid).unwrap();
        assert_eq!(c0.as_object().unwrap().len(), 14);
        assert_eq!(c0["joinedChannels"][0]["id"], "c_def");
        assert_eq!(c0["joinedChannels"][0]["isDefault"], true);
        assert_eq!(c0["joinedChannels"][1]["id"], "c_beta");
        let c_off = arr.iter().find(|v| v["id"] == offline_sid).unwrap();
        assert_eq!(c_off["usable"], true);
        assert_eq!(c_off["presence"], "offline");

        let (st, err) = req_json(
            &app,
            "GET",
            "/api/channel/c_arch/session?runtime=codex",
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "channel_archived");

        // P1-08: GET /api/channel/{id}/session/{sid}/member validates X-Conflua-Session-Id
        let (st, err) = req_json(
            &app,
            "GET",
            &format!("/api/channel/c_def/session/{sid}/member"),
            None,
            Some((
                "X-Conflua-Session-Id",
                "01960000-0000-7000-8000-000000000099",
            )),
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["code"], "session_not_joined");

        // P1-13: GET /member/{mid}/mcp for human -> 422 member_mcp_unsupported
        let (st, err) = req_json(
            &app,
            "GET",
            "/api/channel/c_def/member/m_human/mcp",
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "member_mcp_unsupported");

        // P1-11: POST /member/{mid}/close-session does NOT swallow session_not_found
        *adapter.close_err.lock().unwrap() =
            Some(DomainError::not_found("session_not_found", "会话不存在"));
        let (st, err) = req_json(
            &app,
            "POST",
            "/api/channel/c_def/member/m_bound/close-session",
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "session_not_found");
        assert_eq!(err["outcome"], "rejected");
        assert_eq!(err["sessionId"], sid);
        assert_eq!(err["recovery"], "query_session");
        *adapter.close_err.lock().unwrap() = None;

        // Deliberate optimization: POST /api/session/{sid}/close returns 200 not_found for unbound missing session
        *adapter.close_err.lock().unwrap() =
            Some(DomainError::not_found("session_not_found", "会话不存在"));
        let (st, closed) = req_json(
            &app,
            "POST",
            &format!("/api/session/{offline_sid}/close"),
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(closed["status"], "not_found");
        *adapter.close_err.lock().unwrap() = None;

        // P0-04: POST /member/{mid}/resume structured error & concurrent unbind binding_check
        let (st, err) = req_json(
            &app,
            "POST",
            "/api/channel/c_def/member/m_human/resume",
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "member_resume_unsupported");
        assert_eq!(err["outcome"], "rejected");
        assert_eq!(err["phase"], "resolve_member");

        *adapter.resume_err.lock().unwrap() = Some(
            DomainError::conflict("session_resume_rejected", "resume rejected")
                .with_extra("outcome", json!("rejected"))
                .with_extra("phase", json!("thread_resume"))
                .with_extra("sessionId", json!(sid))
                .with_extra("recovery", json!("refresh_session"))
                .with_extra("unarchived", json!(true)),
        );
        let (st, err) = req_json(
            &app,
            "POST",
            "/api/channel/c_def/member/m_bound/resume",
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "session_resume_rejected");
        assert_eq!(err["outcome"], "rejected");
        assert_eq!(err["phase"], "thread_resume");
        assert_eq!(err["unarchived"], true);
        *adapter.resume_err.lock().unwrap() = None;

        // P1-12 & P2-04: PATCH /member/{mid}/model updates model and appends 'session' event
        let before_events = storage
            .list_room_events_after("r1", "c_def", 0, 200)
            .await
            .unwrap()
            .len();
        let (st, patched) = req_json(
            &app,
            "PATCH",
            "/api/channel/c_def/member/m_bound/model",
            Some(json!({ "session_id": sid, "model": "gpt-5.4-mini", "reasoning_effort": "low" })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(patched["currentModel"], "gpt-5.4-mini");
        let saved_sess = storage
            .find_session("r1", sid)
            .await
            .unwrap()
            .expect("session row exists");
        assert_eq!(saved_sess.model.as_deref(), Some("gpt-5.4-mini"));
        assert_eq!(saved_sess.reasoning_effort.as_deref(), Some("low"));
        let after_events = storage
            .list_room_events_after("r1", "c_def", 0, 200)
            .await
            .unwrap();
        assert!(after_events.len() > before_events);
        assert!(after_events.iter().any(|e| e.kind == "session"));

        // P0-04: concurrent unbind during resume -> 409 session_binding_changed (outcome: partial, phase: binding_check)
        *adapter.unbind_during_resume.lock().unwrap() = Some((
            storage.clone(),
            "r1".into(),
            "c_def".into(),
            "m_bound".into(),
        ));
        let (st, err) = req_json(
            &app,
            "POST",
            "/api/channel/c_def/member/m_bound/resume",
            None,
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "session_binding_changed");
        assert_eq!(err["outcome"], "partial");
        assert_eq!(err["phase"], "binding_check");
        assert_eq!(err["recovery"], "refresh_session");
    }

    #[tokio::test]
    async fn session_create_optional_model_resolves_default_and_effort_from_preferences() {
        struct MultiModelMock;
        impl RuntimeAdapterPort for MultiModelMock {
            fn list_models<'a>(
                &'a self,
                runtime: &'a str,
                session_id: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_models(runtime, session_id)
            }
            fn list_sessions<'a>(
                &'a self,
                _runtime: &'a str,
                _cwd: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!([])) })
            }
            fn list_session_models<'a>(
                &'a self,
                _runtime: &'a str,
                _all: bool,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async {
                    Ok(json!([
                        {
                            "id": "m-a",
                            "model": "m-a",
                            "displayName": "Model A",
                            "supportedReasoningEfforts": ["low", "high"]
                        },
                        {
                            "id": "m-b",
                            "model": "m-b",
                            "displayName": "Model B",
                            "supportedReasoningEfforts": ["low", "medium", "high", "xhigh"]
                        }
                    ]))
                })
            }
            fn create_session<'a>(
                &'a self,
                runtime: &'a str,
                cwd: &'a str,
                model: Option<&'a str>,
                effort: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                let rt = runtime.to_string();
                let c = cwd.to_string();
                let m = model.map(ToOwned::to_owned);
                let e = effort.map(ToOwned::to_owned);
                Box::pin(async move {
                    Ok(json!({
                        "id": "0194f1c1-1111-7000-8000-000000000077",
                        "runtime": rt,
                        "provider": rt,
                        "name": "Created",
                        "status": "idle",
                        "archived": false,
                        "model": m,
                        "reasoningEffort": e,
                        "cwd": c,
                    }))
                })
            }
            fn resume_session<'a>(
                &'a self,
                session_id: &'a str,
                cwd: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.resume_session(session_id, cwd)
            }
            fn interrupt_session<'a>(
                &'a self,
                session_id: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.interrupt_session(session_id)
            }
            fn close_session<'a>(
                &'a self,
                session_id: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.close_session(session_id)
            }
            fn update_session_model<'a>(
                &'a self,
                session_id: &'a str,
                model: Option<&'a str>,
                reasoning_effort: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.update_session_model(session_id, model, reasoning_effort)
            }
            fn list_member_mcp<'a>(
                &'a self,
                session_id: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_member_mcp(session_id)
            }
            fn list_channel_skills<'a>(
                &'a self,
                cwd: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_channel_skills(cwd)
            }
            fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
                NoopRuntimeAdapterPort.apply_codex_proxy()
            }
        }

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("db.sqlite");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 2).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let ws = dir.path().to_string_lossy().to_string();
        let state = AppState::new(
            AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap()
        .with_runtime_adapter(Arc::new(MultiModelMock));
        let app = crate::build_app(state);

        // Multiple selectable models without defaultModel -> defaults to the first enabled model ("m-a") with effort "high"
        let (st, fallback_created) = req_json(
            &app,
            "POST",
            "/api/session",
            Some(json!({ "runtime": "codex", "cwd": ws })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(fallback_created["requestedModel"], "m-a");
        assert_eq!(fallback_created["reasoningEffort"], "high");

        // Configure defaultModel="m-b" and modelReasoningEfforts={"m-b":"xhigh"} -> 201 with resolved values
        let (st, _prefs) = req_json(
            &app,
            "PATCH",
            "/api/preferences",
            Some(json!({
                "agents": {
                    "codex": {
                        "defaultModel": "m-b",
                        "modelReasoningEfforts": { "m-b": "xhigh" }
                    }
                }
            })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        let (st, created) = req_json(
            &app,
            "POST",
            "/api/session",
            Some(json!({ "runtime": "codex", "cwd": ws })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(created["requestedModel"], "m-b");
        assert_eq!(created["reasoningEffort"], "xhigh");

        // Explicitly specifying model="m-a" without reasoningEffort falls back to "high" (D01)
        let (st, created_a) = req_json(
            &app,
            "POST",
            "/api/session",
            Some(json!({ "runtime": "codex", "cwd": ws, "model": "m-a" })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(created_a["requestedModel"], "m-a");
        assert_eq!(created_a["reasoningEffort"], "high");

        // Filtering models to exclude defaultModel clears defaultModel automatically
        let (st, updated_prefs) = req_json(
            &app,
            "PATCH",
            "/api/preferences",
            Some(json!({ "agents": { "codex": { "models": ["m-a"] } } })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(updated_prefs["agents"]["codex"]["defaultModel"], "");
    }
}
