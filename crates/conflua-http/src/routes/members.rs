use axum::body::Bytes;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::models::{
    validate_group_parent, AgentRuntime, Member, MemberContextQuery, MemberGroup, MemberKind,
    Presence, Session,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::repo::member_ops::normalize_workspace_identity;
use conflua_storage::MessageFilter;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::error::{deserialize_some, get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::state::AppState;

/// Compare two workspace paths, tolerating OS symlink aliases (e.g. macOS `/tmp` vs `/private/tmp`).
fn workspace_paths_match(left: &str, right: &str) -> bool {
    let left_trimmed = left.trim();
    let right_trimmed = right.trim();
    if left_trimmed.is_empty() || right_trimmed.is_empty() {
        return false;
    }
    if normalize_workspace_identity(left_trimmed) == normalize_workspace_identity(right_trimmed) {
        return true;
    }
    match (
        std::fs::canonicalize(left_trimmed),
        std::fs::canonicalize(right_trimmed),
    ) {
        (Ok(a), Ok(b)) => {
            a == b
                || normalize_workspace_identity(&a.to_string_lossy())
                    == normalize_workspace_identity(&b.to_string_lossy())
        }
        _ => false,
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateGroupBody {
    name: String,
    #[serde(default)]
    parent_group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateGroupBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    parent_group_id: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateMemberBody {
    name: String,
    #[serde(default)]
    group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum AddMemberSessionBody {
    #[serde(rename_all = "camelCase")]
    Existing {
        id: String,
        #[serde(default = "default_codex")]
        runtime: String,
    },
    #[serde(rename_all = "camelCase")]
    New {
        model: String,
        #[serde(default = "default_codex")]
        runtime: String,
        #[serde(default)]
        reasoning_effort: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AddMemberBody {
    name: String,
    #[serde(default)]
    group_id: Option<String>,
    session: AddMemberSessionBody,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameSessionBody {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateMemberBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    group_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    target_channel_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    session_name: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
struct DeleteGroupQuery {
    #[serde(default)]
    confirm_contents: bool,
    #[serde(default = "default_true")]
    close_session: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RemoveMemberBody {
    #[serde(default = "default_true")]
    close_session: bool,
    #[serde(default)]
    expected_session_id: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BindMemberBody {
    session_id: String,
    #[serde(default)]
    runtime: Option<String>,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContextBody {
    #[serde(default)]
    message_id: Option<String>,
    #[serde(default)]
    message_seq: Option<i64>,
    #[serde(default)]
    keyword: Option<String>,
    #[serde(default)]
    before_seq: Option<i64>,
    #[serde(default)]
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

#[derive(Debug, Deserialize, Default)]
struct GetSessionQuery {
    #[serde(default)]
    runtime: Option<String>,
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
    ch.require_active()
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
        .map_err(|e| {
            let mapped = if e.code == "resource_conflict" {
                DomainError::conflict("member_group_name_conflict", "同级分组名称已存在")
            } else {
                e
            };
            AppError::new(mapped, rid)
        })?;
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
    ch.require_active()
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
        if trimmed.is_empty() || trimmed.contains('\0') {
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
        .map_err(|e| {
            let mapped = if e.code == "resource_conflict" {
                DomainError::conflict("member_group_name_conflict", "同级分组名称已存在")
            } else {
                e
            };
            AppError::new(mapped, rid)
        })?;
    Ok(Json(group).into_response())
}

fn validate_member_name(raw: &str) -> Result<String, DomainError> {
    if raw.chars().any(char::is_control) {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Member name contains control characters",
        ));
    }
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if !(1..=80).contains(&len) {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Member name must contain between 1 and 80 characters",
        ));
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Member name cannot contain whitespace",
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_session_name(raw: &str, max_length: usize) -> Result<String, DomainError> {
    if raw.contains('\0') {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    let normalized = raw.trim();
    if normalized.is_empty() {
        return Err(DomainError::invalid_input(
            "validation_error",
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

fn json_error_response(status: StatusCode, body: Value, rid: &str) -> Response {
    let mut resp = (status, Json(body)).into_response();
    if let Ok(val) = HeaderValue::from_str(rid) {
        resp.headers_mut().insert("x-request-id", val);
    }
    resp
}

async fn build_member_metadata(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<Value, DomainError> {
    let mut room = state.storage.get_room(room_id).await?;
    state.attach_room_repository_key(&mut room);
    let statuses = state
        .storage
        .delivery_status_counts(room_id, channel_id)
        .await?;
    let total = state.storage.count_messages(room_id, channel_id).await?;
    let event_id = state.storage.latest_event_id(room_id, channel_id).await?;
    let mut groups = state
        .storage
        .list_member_groups(room_id, channel_id)
        .await?;
    groups.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    let group_nodes: Vec<Value> = groups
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
        .list_members(room_id, channel_id, true)
        .await?;
    let sessions = state.storage.list_sessions(room_id).await?;
    let room_channels = state.storage.list_channels(room_id, None).await?;
    let mut joined_by_session: HashMap<String, Vec<Value>> = HashMap::new();
    for channel in &room_channels {
        let ch_members = if channel.id == channel_id {
            members
                .iter()
                .filter(|m| m.deleted_at.is_none())
                .cloned()
                .collect()
        } else {
            state
                .storage
                .list_members(room_id, &channel.id, false)
                .await?
        };
        let mut seen_sessions = HashSet::new();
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
    let session_values: Vec<Value> = sessions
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
    let summary = json!({
        "totalMessages": total,
        "queuedCount": statuses.get("queued").copied().unwrap_or(0),
        "receivedCount": statuses.get("received").copied().unwrap_or(0),
        "pendingCount": statuses.get("pending").copied().unwrap_or(0),
        "submittingCount": statuses.get("submitting").copied().unwrap_or(0),
        "rejectedCount": statuses.get("rejected").copied().unwrap_or(0),
        "unknownCount": statuses.get("unknown").copied().unwrap_or(0),
    });
    Ok(json!({
        "room": room,
        "groups": group_nodes,
        "members": members,
        "sessions": session_values,
        "summary": summary,
        "eventId": event_id,
    }))
}

fn changed_member_json(
    member: &Member,
    channel_id: Option<&str>,
    metadata: Value,
    session_close: Option<Value>,
) -> Value {
    let mut val = serde_json::to_value(member).unwrap_or_else(|_| json!({}));
    if let Some(obj) = val.as_object_mut() {
        if let Some(cid) = channel_id {
            obj.insert("channelId".into(), json!(cid));
        }
        obj.insert("metadata".into(), metadata);
        if let Some(sc) = session_close {
            obj.insert("sessionClose".into(), sc);
        }
    }
    val
}

enum SessionRenameErr {
    Unsupported(String),
    NotFound(String),
    Rejected(String),
    Unavailable(String),
}

impl SessionRenameErr {
    fn status(&self) -> StatusCode {
        match self {
            Self::Unsupported(_) => StatusCode::BAD_REQUEST,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Rejected(_) => StatusCode::CONFLICT,
            Self::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    fn code(&self) -> &'static str {
        match self {
            Self::Unsupported(_) => "session_rename_unsupported",
            Self::NotFound(_) => "session_not_found",
            Self::Rejected(_) => "session_rename_rejected",
            Self::Unavailable(_) => "codex_daemon_unavailable",
        }
    }

    fn direct_message(&self) -> &str {
        match self {
            Self::Unsupported(m) | Self::NotFound(m) | Self::Rejected(m) | Self::Unavailable(m) => {
                m
            }
        }
    }

    fn partial_error_message(&self) -> &str {
        match self {
            Self::Unavailable(_) => "会话服务暂不可用，请稍后重试",
            other => other.direct_message(),
        }
    }
}

struct CodexRenamedSnapshot {
    id: String,
    provider: Option<String>,
    name: String,
    status: String,
    archived: bool,
    model: Option<String>,
    reasoning_effort: Option<String>,
    cwd: Option<String>,
    usable: bool,
}

async fn rename_codex_session_rpc(
    state: &AppState,
    session_id: &str,
    new_name: &str,
) -> Result<CodexRenamedSnapshot, SessionRenameErr> {
    let payload = match state
        .runtime_adapter
        .rename_session(session_id, new_name)
        .await
    {
        Ok(val) => val,
        Err(err) => {
            return Err(match err.code.as_str() {
                "session_not_found" => SessionRenameErr::NotFound(err.message),
                "session_rename_rejected" => SessionRenameErr::Rejected(err.message),
                "session_rename_unsupported" => SessionRenameErr::Unsupported(err.message),
                _ => match err.kind {
                    DomainErrorKind::NotFound => SessionRenameErr::NotFound(err.message),
                    DomainErrorKind::Conflict => SessionRenameErr::Rejected(err.message),
                    DomainErrorKind::InvalidInput => SessionRenameErr::Unsupported(err.message),
                    _ => SessionRenameErr::Unavailable(err.message),
                },
            });
        }
    };

    let returned_id = payload
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(session_id)
        .to_string();
    let returned_name = payload
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(new_name)
        .to_string();
    let raw_status = payload
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("idle");
    let status = match raw_status {
        "active" | "busy" => "active",
        "offline" | "notLoaded" | "not_loaded" => "offline",
        "error" | "systemError" => "error",
        "unavailable" => "unavailable",
        _ => "idle",
    }
    .to_string();
    let archived = payload
        .get("archived")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let usable = payload
        .get("usable")
        .and_then(Value::as_bool)
        .unwrap_or(!archived && matches!(status.as_str(), "idle" | "active" | "offline"));
    let provider = payload
        .get("provider")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let model = payload
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let reasoning_effort = payload
        .get("reasoningEffort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let cwd = payload
        .get("cwd")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let _ = state
        .storage
        .update_session_name_globally(session_id, &returned_name, Utc::now())
        .await;

    Ok(CodexRenamedSnapshot {
        id: returned_id,
        provider,
        name: returned_name,
        status,
        archived,
        model,
        reasoning_effort,
        cwd,
        usable,
    })
}

async fn rename_codex_session_for_member(
    state: &AppState,
    room_id: &str,
    session_id: &str,
    new_name: &str,
) -> Result<(), SessionRenameErr> {
    let stored = state
        .storage
        .find_session(room_id, session_id)
        .await
        .map_err(|_| SessionRenameErr::Unavailable("无法读取会话信息，请稍后重试".into()))?;
    let runtime = stored
        .as_ref()
        .map(|s| s.runtime.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "codex".to_string());
    if runtime != "codex" {
        return Err(SessionRenameErr::Unsupported(
            "当前智能体运行时不支持修改会话名称".into(),
        ));
    }
    let _ = rename_codex_session_rpc(state, session_id, new_name).await?;
    Ok(())
}

enum SessionCloseErr {
    Rejected { code: String, message: String },
    Unknown { code: String, message: String },
}

impl SessionCloseErr {
    fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown { .. })
    }

    fn code(&self) -> &str {
        match self {
            Self::Rejected { code, .. } | Self::Unknown { code, .. } => code,
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Rejected { message, .. } | Self::Unknown { message, .. } => message,
        }
    }

    fn status_label(&self) -> &'static str {
        if self.is_unknown() {
            "unknown"
        } else {
            "rejected"
        }
    }
}

fn is_session_not_found_error(err: &DomainError) -> bool {
    if err.code == "session_not_found" {
        return true;
    }
    let lower = err.message.to_ascii_lowercase();
    [
        "not found",
        "not loaded",
        "no rollout found",
        "does not exist",
        "unknown thread",
    ]
    .iter()
    .any(|tok| lower.contains(tok))
}

async fn close_session_if_unreferenced(
    state: &AppState,
    session_id: &str,
) -> Result<Option<&'static str>, SessionCloseErr> {
    let remaining = state
        .storage
        .count_active_session_bindings(session_id)
        .await
        .map_err(|e| SessionCloseErr::Unknown {
            code: "session_close_unknown".into(),
            message: e.message,
        })?;
    if remaining > 0 {
        return Ok(None);
    }
    remember_runtime_from_storage(state, session_id).await;
    match state.runtime_adapter.close_session(session_id).await {
        Ok(_) => Ok(Some("closed")),
        Err(err) => {
            if is_session_not_found_error(&err) {
                Ok(Some("not_found"))
            } else if matches!(
                err.kind,
                DomainErrorKind::Conflict | DomainErrorKind::InvalidInput
            ) || err.code == "runtime_rpc_rejected"
            {
                Err(SessionCloseErr::Rejected {
                    code: "session_close_rejected".into(),
                    message: err.message,
                })
            } else {
                Err(SessionCloseErr::Unknown {
                    code: "session_close_unknown".into(),
                    message: err.message,
                })
            }
        }
    }
}

async fn delete_group(
    State(state): State<AppState>,
    Path((channel_id, group_id)): Path<(String, String)>,
    Query(query): Query<DeleteGroupQuery>,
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
    let deleted = state
        .storage
        .delete_member_group_subtree_atomic(
            &ch.room_id,
            &ch.id,
            &group_id,
            query.confirm_contents,
            Utc::now(),
        )
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    if query.close_session {
        let mut seen_sessions = HashSet::new();
        let mut failures: Vec<(String, SessionCloseErr)> = Vec::new();
        for member in &deleted.removed_members {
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
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let name = validate_member_name(&body.name).map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(ref gid) = body.group_id {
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
        group_id: body.group_id,
        name,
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
            AppError::new(mapped, rid.clone())
        })?;
    let _ = state
        .storage
        .append_room_event(&ch.room_id, &ch.id, "room", &ch.room_id, None)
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

async fn update_member(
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
            if raw.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 128 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            Some(trimmed.to_string())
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
        let target_cid = target_channel_id.as_deref().expect("checked");
        let outcome = state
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
                .append_room_event(&ch.room_id, &ch.id, "room", &ch.room_id, None)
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
        .append_room_event(&ch.room_id, &ch.id, "room", &ch.room_id, None)
        .await;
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

async fn remove_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    raw_body: Bytes,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let body: RemoveMemberBody = if raw_body.trim_ascii().is_empty() {
        RemoveMemberBody {
            close_session: true,
            expected_session_id: None,
        }
    } else {
        serde_json::from_slice(&raw_body).map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?
    };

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
            Some(trimmed.to_string())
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
        .append_room_event(&ch.room_id, &ch.id, "room", &ch.room_id, None)
        .await;
    member.deleted_at = Some(now);
    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let mut session_close_val: Option<Value> = None;
    if body.close_session {
        if let Some(ref sid) = member.session_id {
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
            match close_session_if_unreferenced(&state, sid).await {
                Ok(Some(status_str)) => {
                    session_close_val = Some(json!({
                        "sessionId": sid,
                        "status": status_str,
                    }));
                }
                Ok(None) => {}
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
            session_close_val,
        )),
    )
        .into_response())
}

fn parse_strict_runtime(raw: &str) -> Result<AgentRuntime, DomainError> {
    AgentRuntime::parse(raw.trim()).ok_or_else(|| {
        DomainError::invalid_input("validation_error", format!("Unsupported runtime: {raw}"))
    })
}

fn session_activity_for(runtime: &str, presence: Presence) -> String {
    let rt = runtime.trim().to_ascii_lowercase();
    match (rt.as_str(), presence) {
        ("antigravity", Presence::Available) => "Antigravity 会话空闲".into(),
        ("antigravity", Presence::Busy) => "Antigravity 会话忙碌，消息可直接投递".into(),
        ("antigravity", Presence::Offline) => {
            "Antigravity 会话离线，当前未建立托管连接；可恢复会话或发送消息自动接管".into()
        }
        ("grok", Presence::Available) => "Grok Build 会话空闲".into(),
        ("grok", Presence::Busy) => "Grok Build 会话忙碌，消息将在当前轮次结束后投递".into(),
        ("grok", Presence::Offline) => {
            "Grok Build 会话离线；可恢复会话或发送消息建立托管连接".into()
        }
        ("claude", Presence::Available) => "Claude Code 会话空闲".into(),
        ("claude", Presence::Busy) => "Claude Code 会话忙碌，消息将在当前轮次结束后投递".into(),
        ("claude", Presence::Offline) => {
            "Claude Code 会话离线；可恢复会话或发送消息建立托管连接".into()
        }
        (_, Presence::Available) => "共享 Codex 会话空闲".into(),
        (_, Presence::Busy) => "共享 Codex 会话忙碌，消息可排队".into(),
        (_, Presence::Offline) => "共享 Codex 会话离线".into(),
        _ => "未绑定会话".into(),
    }
}

fn presence_from_session_status(status: &str, archived: bool) -> Presence {
    if archived {
        return Presence::Unknown;
    }
    match status {
        "idle" => Presence::Available,
        "active" | "busy" => Presence::Busy,
        "offline" => Presence::Offline,
        _ => Presence::Unknown,
    }
}

async fn find_runtime_session_candidate(
    state: &AppState,
    runtime: &str,
    cwd: &str,
    session_id: &str,
) -> Option<Value> {
    if let Ok(raw) = state.runtime_adapter.list_sessions(runtime, cwd).await {
        if let Some(found) = raw.as_array().and_then(|arr| {
            arr.iter().find(|item| {
                item.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.eq_ignore_ascii_case(session_id))
            })
        }) {
            return Some(found.clone());
        }
    }
    if !cwd.is_empty() {
        if let Ok(raw) = state.runtime_adapter.list_sessions(runtime, "").await {
            if let Some(found) = raw.as_array().and_then(|arr| {
                arr.iter().find(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id.eq_ignore_ascii_case(session_id))
                })
            }) {
                return Some(found.clone());
            }
        }
    }
    None
}

async fn add_member(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<AddMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let name = validate_member_name(&body.name).map_err(|e| AppError::new(e, rid.clone()))?;
    let group_id = match body.group_id {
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
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            Some(trimmed.to_string())
        }
    };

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

    let now = Utc::now();
    let (session, created_new_session) = match body.session {
        AddMemberSessionBody::Existing { id, runtime } => {
            if id.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let sid = id.trim().to_string();
            if sid.is_empty() || sid.chars().count() > 128 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Session ID cannot be blank"),
                    rid,
                ));
            }
            let rt = parse_strict_runtime(&runtime).map_err(|e| AppError::new(e, rid.clone()))?;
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

            let rt_candidate =
                find_runtime_session_candidate(&state, rt.as_str(), &cwd, &sid).await;
            let stored_global = state
                .storage
                .find_session_globally(&sid)
                .await
                .map_err(|e| AppError::new(e, rid.clone()))?;

            let session = if let Some(item) = rt_candidate {
                let archived = item
                    .get("archived")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let status = item.get("status").and_then(Value::as_str).unwrap_or("idle");
                if archived {
                    return Err(AppError::new(
                        DomainError::conflict(
                            "session_archived",
                            "会话已归档；请在原会话客户端恢复后刷新",
                        )
                        .with_extra("sessionId", json!(sid)),
                        rid,
                    ));
                }
                if status == "error" {
                    return Err(AppError::new(
                        DomainError::conflict("session_error", "会话状态异常；请检查原会话后刷新")
                            .with_extra("sessionId", json!(sid)),
                        rid,
                    ));
                }
                if !matches!(status, "idle" | "active" | "offline") {
                    return Err(AppError::new(
                        DomainError::conflict(
                            "session_not_connected",
                            "未接入当前消息通道，请刷新后重试",
                        )
                        .with_extra("sessionId", json!(sid)),
                        rid,
                    ));
                }
                if let Some(item_cwd) = item
                    .get("cwd")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !workspace_paths_match(item_cwd, &cwd) {
                        return Err(AppError::new(
                            DomainError::conflict(
                                "session_directory_mismatch",
                                "会话工作目录与频道工作目录不一致或无法核验",
                            )
                            .with_extra("sessionId", json!(sid)),
                            rid,
                        ));
                    }
                }
                let item_rt = item
                    .get("runtime")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(rt.as_str())
                    .to_string();
                let item_provider = item
                    .get("provider")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&item_rt)
                    .to_string();
                let item_name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&sid)
                    .to_string();
                let item_model = item
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .or_else(|| stored_global.as_ref().and_then(|g| g.session.model.clone()));
                Session {
                    id: sid.clone(),
                    name: item_name,
                    provider: item_provider,
                    can_rename: item_rt == "codex",
                    runtime: item_rt,
                    model: item_model,
                    presence: presence_from_session_status(status, archived),
                    observed_at: Some(now),
                }
            } else if let Some(rec) = stored_global {
                if !workspace_paths_match(&rec.workspace_path, &cwd) {
                    return Err(AppError::new(
                        DomainError::conflict(
                            "session_directory_mismatch",
                            "会话工作目录与频道工作目录不一致或无法核验",
                        )
                        .with_extra("sessionId", json!(sid)),
                        rid,
                    ));
                }
                let mut sess = rec.session;
                sess.observed_at = Some(now);
                sess
            } else {
                return Err(AppError::new(
                    DomainError::not_found("session_not_found", "会话不存在或无法查询"),
                    rid,
                ));
            };
            (session, false)
        }
        AddMemberSessionBody::New {
            model,
            runtime,
            reasoning_effort,
        } => {
            if model.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let model_trimmed = model.trim().to_string();
            if model_trimmed.is_empty() || model_trimmed.chars().count() > 200 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Model cannot be blank"),
                    rid,
                ));
            }
            let rt = parse_strict_runtime(&runtime).map_err(|e| AppError::new(e, rid.clone()))?;
            let effort = match reasoning_effort {
                None => None,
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
                            DomainError::invalid_input(
                                "validation_error",
                                "Reasoning effort cannot be blank",
                            ),
                            rid,
                        ));
                    }
                    Some(trimmed.to_string())
                }
            };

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
                        DomainError::unavailable("session_create_unknown", "创建会话未返回会话 ID"),
                        rid.clone(),
                    )
                })?
                .to_string();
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
                    presence,
                    observed_at: Some(now),
                },
                true,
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
    let activity = session_activity_for(&session.runtime, session.presence);
    let member = Member {
        id: new_tsid(),
        kind: MemberKind::Agent,
        session_id: Some(session.id.clone()),
        group_id,
        name,
        initials,
        presence: session.presence,
        activity,
        activity_source: session.runtime.clone(),
        observed_at: Some(now),
        deleted_at: None,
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
        .append_room_event(&ch.room_id, &ch.id, "room", &ch.room_id, None)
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

async fn bind_member(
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
    let sid = body.session_id.trim().to_string();
    if sid.is_empty() || sid.chars().count() > 128 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Session ID cannot be blank"),
            rid,
        ));
    }
    let explicit_runtime = match body.runtime.as_deref() {
        Some(raw) => Some(parse_strict_runtime(raw).map_err(|e| AppError::new(e, rid.clone()))?),
        None => None,
    };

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
    if member.kind == MemberKind::Human {
        return Err(AppError::new(
            DomainError::invalid_input("human_member_bind_forbidden", "不能给固定用户成员绑定会话"),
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
    let probe_runtime = explicit_runtime
        .map(AgentRuntime::as_str)
        .or_else(|| {
            existing_session
                .as_ref()
                .map(|s| s.runtime.as_str())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("codex");

    let rt_candidate = find_runtime_session_candidate(&state, probe_runtime, &cwd, &sid).await;
    if let Some(ref item) = rt_candidate {
        if let Some(item_cwd) = item
            .get("cwd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !workspace_paths_match(item_cwd, &cwd) {
                return Err(AppError::new(
                    DomainError::conflict(
                        "session_directory_mismatch",
                        "会话工作目录与频道工作目录不一致或无法核验",
                    )
                    .with_extra("sessionId", json!(sid)),
                    rid,
                ));
            }
        }
    }

    let (bound_runtime, presence) = if let Some(item) = rt_candidate {
        let rt_str = item
            .get("runtime")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(probe_runtime)
            .to_string();
        let provider = body
            .provider
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                item.get("provider")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| rt_str.clone());
        let sess_name = body
            .name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                item.get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| sid.clone());
        let sess_model = body.model.or_else(|| {
            item.get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        });
        let status = item.get("status").and_then(Value::as_str).unwrap_or("idle");
        let archived = item
            .get("archived")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let p = match presence_from_session_status(status, archived) {
            Presence::Unknown => Presence::Available,
            other => other,
        };
        state
            .storage
            .upsert_session(
                &ch.room_id,
                &Session {
                    id: sid.clone(),
                    name: sess_name,
                    provider,
                    can_rename: rt_str == "codex",
                    runtime: rt_str.clone(),
                    presence: p,
                    model: sess_model,
                    observed_at: Some(now),
                },
            )
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        (rt_str, p)
    } else if let Some(sess) = existing_session {
        let p = match sess.presence {
            Presence::Unknown => Presence::Available,
            other => other,
        };
        (sess.runtime, p)
    } else {
        let rt_str = probe_runtime.to_string();
        let provider = body
            .provider
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| rt_str.clone());
        let sess_name = body
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| sid.clone());
        state
            .storage
            .upsert_session(
                &ch.room_id,
                &Session {
                    id: sid.clone(),
                    name: sess_name,
                    provider,
                    can_rename: rt_str == "codex",
                    runtime: rt_str.clone(),
                    presence: Presence::Available,
                    model: body.model,
                    observed_at: Some(now),
                },
            )
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        (rt_str, Presence::Available)
    };

    state
        .runtime_adapter
        .remember_session_runtime(&sid, &bound_runtime);
    member.session_id = Some(sid);
    member.presence = presence;
    member.activity = session_activity_for(&bound_runtime, presence);
    member.activity_source = bound_runtime;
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
        .append_room_event(&ch.room_id, &ch.id, "room", &ch.room_id, None)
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
    if member
        .session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_none()
    {
        return Err(AppError::new(
            DomainError::conflict("member_not_bound", "该成员当前未绑定会话"),
            rid,
        ));
    }
    let now = Utc::now();
    member.session_id = None;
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
        .append_room_event(&ch.room_id, &ch.id, "room", &ch.room_id, None)
        .await;
    let metadata = build_member_metadata(&state, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(changed_member_json(&member, None, metadata, None)).into_response())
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateSessionBody {
    #[serde(default = "default_codex")]
    runtime: String,
    #[serde(alias = "cwd")]
    working_path: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    reasoning_effort: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateSessionModelBody {
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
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
                None => DomainError::invalid_input("member_not_bound", "成员未绑定会话"),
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
    let resolved = resolve_member_session(
        &state,
        &channel_id,
        &member_id,
        &rid,
        true,
        Some(("member_interrupt_unsupported", "该成员不支持打断")),
    )
    .await?;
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
    let sid = match (&member.kind, member.session_id.as_deref()) {
        (MemberKind::Agent, Some(s)) if !s.is_empty() => s.to_string(),
        _ => {
            return Err(AppError::new(
                DomainError::conflict("member_resume_unsupported", "该成员不支持恢复会话"),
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

    let res = state
        .runtime_adapter
        .resume_session(&sid, &cwd)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let status = res.get("status").and_then(Value::as_str).unwrap_or("idle");
    let presence = match presence_from_session_status(status, false) {
        Presence::Unknown => Presence::Available,
        other => other,
    };
    let resumed_name = res
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let resumed_model = res
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let activity = session_activity_for(&runtime, presence);
    let refreshed = state
        .storage
        .update_member_and_session_presence_atomic(
            &ch.room_id,
            &ch.id,
            &member_id,
            &sid,
            presence,
            &activity,
            &runtime,
            resumed_name,
            resumed_model,
            Utc::now(),
        )
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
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
    let sid = match (&member.kind, member.session_id.as_deref()) {
        (MemberKind::Agent, Some(s)) if !s.is_empty() => s.to_string(),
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

    if let Err(err) = state.runtime_adapter.close_session(&sid).await {
        if !is_session_not_found_error(&err) {
            return Err(AppError::new(err, rid));
        }
    }

    let activity = session_activity_for(&runtime, Presence::Offline);
    let refreshed = state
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
            Utc::now(),
        )
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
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
    let resolved = resolve_member_session(
        &state,
        &channel_id,
        &member_id,
        &rid,
        true,
        Some(("member_model_unsupported", "该成员不支持模型切换")),
    )
    .await?;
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
    let cwd = body.working_path.trim();
    if cwd.is_empty() || cwd.chars().count() > 500 {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Working path cannot be blank"),
            rid,
        ));
    }
    let model = match body.model.as_deref() {
        Some(raw) => {
            if raw.contains('\0') || raw.trim().is_empty() || raw.trim().chars().count() > 200 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Model cannot be blank"),
                    rid,
                ));
            }
            Some(raw.trim())
        }
        None => None,
    };
    let effort = match body.reasoning_effort.as_deref() {
        Some(raw) => {
            if raw.contains('\0') || raw.trim().is_empty() || raw.trim().chars().count() > 64 {
                return Err(AppError::new(
                    DomainError::invalid_input(
                        "validation_error",
                        "Reasoning effort cannot be blank",
                    ),
                    rid,
                ));
            }
            Some(raw.trim())
        }
        None => None,
    };
    let created = state
        .runtime_adapter
        .create_session(runtime.as_str(), cwd, model, effort)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

async fn patch_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<RenameSessionBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let new_name = normalize_session_name(&body.name, state.config.session_name_max_length)
        .map_err(|e| AppError::new(e, rid.clone()))?;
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
        if let Some(candidate_cwd) = item_cwd.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            if !cwd.trim().is_empty() && !workspace_paths_match(candidate_cwd, &cwd) {
                continue;
            }
        }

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
    query: Result<Query<GetSessionQuery>, axum::extract::rejection::QueryRejection>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let Query(query) = query.map_err(|_| {
        AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid.clone(),
        )
    })?;
    if session_id.contains('\0') || session_id.trim().is_empty() {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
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
            let (status, code, outcome) = if matches!(
                err.kind,
                DomainErrorKind::Conflict | DomainErrorKind::InvalidInput
            ) || err.code == "runtime_rpc_rejected"
            {
                (StatusCode::CONFLICT, "session_close_rejected", "rejected")
            } else {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "session_close_unknown",
                    "unknown",
                )
            };
            return Ok(json_error_response(
                status,
                json!({
                    "code": code,
                    "error": err.message,
                    "requestId": rid,
                    "outcome": outcome,
                    "sessionId": session_id,
                    "recovery": "query_session",
                }),
                &rid,
            ));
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
) -> Response {
    let bindings: Vec<Value> = state
        .storage
        .list_active_session_bindings(&session_id)
        .await
        .unwrap_or_default()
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
        .route("/channel/{channel_id}/member/add", post(add_member))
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
            post(remove_member),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{BoxFuture, NoopRuntimeAdapterPort, RuntimeAdapterPort};
    use axum::body::Body;
    use axum::http::{header, Request};
    use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use std::sync::{Arc, Mutex};
    use tempfile::tempdir;
    use tower::ServiceExt;

    #[derive(Default)]
    struct RecordingRuntimeAdapter {
        closed_sessions: Mutex<Vec<String>>,
    }

    impl RuntimeAdapterPort for RecordingRuntimeAdapter {
        fn list_models<'a>(
            &'a self,
            runtime: &'a str,
            session_id: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_models(runtime, session_id)
        }

        fn list_sessions<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.list_sessions(runtime, cwd)
        }

        fn create_session<'a>(
            &'a self,
            runtime: &'a str,
            cwd: &'a str,
            model: Option<&'a str>,
            effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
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
            let sid = session_id.to_string();
            self.closed_sessions.lock().unwrap().push(sid.clone());
            Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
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

    async fn setup_app() -> (
        tempfile::TempDir,
        Storage,
        Arc<RecordingRuntimeAdapter>,
        Router,
    ) {
        let dir = tempdir().unwrap();
        let db = dir.path().join("members_http.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();
        let ws = dir.path().to_string_lossy().to_string();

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
            })
            .await
            .unwrap();
        for (cid, name, is_def) in [("c1", "default", true), ("c2", "dev", false)] {
            storage
                .insert_channel(&Channel {
                    id: cid.into(),
                    room_id: "r1".into(),
                    name: name.into(),
                    description: String::new(),
                    working_path: ws.clone(),
                    is_default: is_def,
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
        }
        let adapter = Arc::new(RecordingRuntimeAdapter::default());
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap()
        .with_runtime_adapter(adapter.clone());
        let app = crate::build_app(state);
        (dir, storage, adapter, app)
    }

    async fn json_req(
        app: &Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);
        let req_body = match body {
            Some(v) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        let resp = app
            .clone()
            .oneshot(builder.body(req_body).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let val = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, val)
    }

    #[tokio::test]
    async fn member_update_migration_partial_rename_and_session_close_linkage() {
        let (_dir, storage, adapter, app) = setup_app().await;
        let now = Utc::now();

        // Create group g1 and nested g2 in c1
        let (st, g1) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/group",
            Some(json!({ "name": "G1" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let g1_id = g1["id"].as_str().unwrap().to_string();

        // Create member m1 in g1
        let (st, m1) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member",
            Some(json!({ "name": "Alice", "groupId": g1_id })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let m1_id = m1["id"].as_str().unwrap().to_string();

        // Reject invalid name with whitespace
        let (st, err) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/c1/member/{m1_id}"),
            Some(json!({ "name": "bad name" })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // Reject unknown field (extra="forbid" parity with Python UpdateMember)
        let (st, err) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/c1/member/{m1_id}"),
            Some(json!({ "clearGroup": true })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // Clear group via explicit groupId: null, then restore to g1_id
        let (st, cleared) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/c1/member/{m1_id}"),
            Some(json!({ "groupId": null })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(cleared["groupId"].is_null());
        let (st, restored) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/c1/member/{m1_id}"),
            Some(json!({ "groupId": g1_id })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(restored["groupId"], g1_id);

        // Bind an antigravity session (non-codex -> sessionName unsupported)
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess-agy".into(),
                    name: "agy-1".into(),
                    provider: "antigravity".into(),
                    runtime: "antigravity".into(),
                    model: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
        let (st, _) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{m1_id}/bind"),
            Some(json!({ "sessionId": "sess-agy", "runtime": "antigravity" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);

        // Update member name + sessionName on non-codex -> 409 member_update_partial!
        let (st, partial) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/c1/member/{m1_id}"),
            Some(json!({ "name": "Alice2", "sessionName": "NewTitle" })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(partial["code"], "member_update_partial");
        assert_eq!(partial["outcome"], "partial");
        assert_eq!(partial["details"]["member"]["name"], "Alice2");
        assert_eq!(
            partial["details"]["sessionRenameError"]["code"],
            "session_rename_unsupported"
        );

        // Migrate m1 -> c2 (clears group, does NOT close session)
        let (st, migrated) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/c1/member/{m1_id}"),
            Some(json!({ "targetChannelId": "c2" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(migrated["channelId"], "c2");
        assert!(migrated["groupId"].is_null());
        assert_eq!(migrated["sessionId"], "sess-agy");
        assert!(adapter.closed_sessions.lock().unwrap().is_empty());
        let migrated_id = migrated["id"].as_str().unwrap().to_string();

        // Also bind sess-agy in c1 inside g1 so we can test shared session protection
        let (st, m_shared) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member",
            Some(json!({ "name": "SharedBot", "groupId": g1_id })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let m_shared_id = m_shared["id"].as_str().unwrap().to_string();
        let (st, _) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{m_shared_id}/bind"),
            Some(json!({ "sessionId": "sess-agy", "runtime": "antigravity" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);

        // DELETE group without confirm_contents -> 409 member_group_not_empty
        let (st, err) = json_req(
            &app,
            "DELETE",
            &format!("/api/channel/c1/member/group/{g1_id}"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "member_group_not_empty");

        // DELETE group with confirm_contents=true&close_session=true:
        // sess-agy is STILL bound in c2 -> must NOT close session!
        let (st, _) = json_req(
            &app,
            "DELETE",
            &format!(
                "/api/channel/c1/member/group/{g1_id}?confirm_contents=true&close_session=true"
            ),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::NO_CONTENT);
        assert!(adapter.closed_sessions.lock().unwrap().is_empty());

        // Plain DELETE /member/{id} must NOT close its bound session (preserves session).
        let (st, m_plain) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member",
            Some(json!({ "name": "KeepSessionBot" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let m_plain_id = m_plain["id"].as_str().unwrap().to_string();
        let (st, _) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{m_plain_id}/bind"),
            Some(json!({ "sessionId": "sess-keep", "runtime": "antigravity" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let (st, plain_del) = json_req(
            &app,
            "DELETE",
            &format!("/api/channel/c1/member/{m_plain_id}"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(plain_del.get("sessionClose").is_none());
        assert!(adapter.closed_sessions.lock().unwrap().is_empty());

        // Now POST /remove on the last binding in c2 with default closeSession=true -> MUST close sess-agy!
        let (st, removed_resp) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c2/member/{migrated_id}/remove"),
            Some(json!({})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(removed_resp["sessionClose"]["sessionId"], "sess-agy");
        assert_eq!(removed_resp["sessionClose"]["status"], "closed");
        assert_eq!(*adapter.closed_sessions.lock().unwrap(), vec!["sess-agy"]);
    }

    #[tokio::test]
    async fn member_add_bind_archived_guards_and_session_control_contracts() {
        #[derive(Default)]
        struct FullMockAdapter {
            closed: Mutex<Vec<String>>,
            created_counter: Mutex<u64>,
            sessions: Mutex<Vec<Value>>,
        }

        impl RuntimeAdapterPort for FullMockAdapter {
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
                let list = self.sessions.lock().unwrap().clone();
                Box::pin(async move { Ok(Value::Array(list)) })
            }

            fn create_session<'a>(
                &'a self,
                runtime: &'a str,
                cwd: &'a str,
                model: Option<&'a str>,
                effort: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                let mut cnt = self.created_counter.lock().unwrap();
                *cnt += 1;
                let id = format!("00000000-0000-4000-8000-0000000000{:02}", *cnt);
                let rt = runtime.to_string();
                let cwd_s = cwd.to_string();
                let m = model.unwrap_or("gpt-5.4").to_string();
                let e = effort.map(ToOwned::to_owned);
                let entry = json!({
                    "id": id,
                    "provider": "openai",
                    "runtime": rt,
                    "name": "New Mock Session",
                    "status": "idle",
                    "archived": false,
                    "model": m,
                    "reasoningEffort": e,
                    "cwd": cwd_s,
                });
                self.sessions.lock().unwrap().push(entry.clone());
                Box::pin(async move { Ok(entry) })
            }

            fn resume_session<'a>(
                &'a self,
                session_id: &'a str,
                cwd: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                let sid = session_id.to_string();
                let cwd_s = cwd.to_string();
                Box::pin(async move {
                    Ok(json!({
                        "id": sid,
                        "provider": "openai",
                        "runtime": "codex",
                        "name": "Resumed Session",
                        "status": "idle",
                        "cwd": cwd_s,
                    }))
                })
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
                let sid = session_id.to_string();
                self.closed.lock().unwrap().push(sid.clone());
                Box::pin(async move { Ok(json!({ "sessionId": sid, "status": "closed" })) })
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
        let db = dir.path().join("phase2_members.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();
        let ws = dir.path().to_string_lossy().to_string();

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
            })
            .await
            .unwrap();
        for (cid, name, is_def, status) in [
            ("c1", "default", true, ChannelStatus::Active),
            ("c2", "dev", false, ChannelStatus::Active),
            ("c_arch", "arch", false, ChannelStatus::Archived),
        ] {
            storage
                .insert_channel(&Channel {
                    id: cid.into(),
                    room_id: "r1".into(),
                    name: name.into(),
                    description: String::new(),
                    working_path: ws.clone(),
                    is_default: is_def,
                    status,
                    workspace_kind: WorkspaceKind::Existing,
                    branch: None,
                    base_branch: None,
                    base_commit: None,
                    created_at: Some(now),
                    archived_at: (status == ChannelStatus::Archived).then_some(now),
                })
                .await
                .unwrap();
        }
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "user".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                },
            )
            .await
            .unwrap();
        storage
            .insert_member_group(&MemberGroup {
                id: "g_arch".into(),
                room_id: "r1".into(),
                channel_id: "c_arch".into(),
                name: "ExistingArchGroup".into(),
                parent_group_id: None,
                deleted_at: None,
            })
            .await
            .unwrap();

        let adapter = Arc::new(FullMockAdapter::default());
        adapter.sessions.lock().unwrap().push(json!({
            "id": "11111111-1111-4111-8111-111111111111",
            "provider": "openai",
            "runtime": "codex",
            "name": "Existing Session",
            "status": "idle",
            "archived": false,
            "model": "gpt-5.4",
            "cwd": ws,
        }));
        adapter.sessions.lock().unwrap().push(json!({
            "id": "22222222-2222-4222-8222-222222222222",
            "provider": "openai",
            "runtime": "codex",
            "name": "Wrong Dir Session",
            "status": "idle",
            "archived": false,
            "model": "gpt-5.4",
            "cwd": "/tmp/some-other-dir-for-mismatch",
        }));

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap()
        .with_runtime_adapter(adapter.clone());
        let app = crate::build_app(state);

        // 1. Archived channel rejects group create & update with 409 channel_archived
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c_arch/member/group",
            Some(json!({ "name": "Nope" })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "channel_archived");

        let (st, err) = json_req(
            &app,
            "PATCH",
            "/api/channel/c_arch/member/group/g_arch",
            Some(json!({ "name": "Nope2" })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "channel_archived");

        // 2. POST /member/add with kind="new" creates session and returns 201 ChangedMember
        let (st, added_new) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/add",
            Some(json!({
                "name": "NewBot",
                "session": { "kind": "new", "model": "gpt-5.4", "runtime": "codex" }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(added_new["name"], "NewBot");
        assert!(added_new["metadata"]["room"]["id"] == "r1");
        let new_sid = added_new["sessionId"].as_str().unwrap().to_string();
        let new_mid = added_new["id"].as_str().unwrap().to_string();

        // POST /member/add with kind="existing" (matching cwd) -> 201
        let (st, added_existing) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/add",
            Some(json!({
                "name": "ExistingBot",
                "session": {
                    "kind": "existing",
                    "id": "11111111-1111-4111-8111-111111111111",
                    "runtime": "codex"
                }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(
            added_existing["sessionId"],
            "11111111-1111-4111-8111-111111111111"
        );

        // Duplicate session in same channel -> 409 member_session_conflict
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/add",
            Some(json!({
                "name": "DupSessBot",
                "session": {
                    "kind": "existing",
                    "id": "11111111-1111-4111-8111-111111111111",
                    "runtime": "codex"
                }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "member_session_conflict");

        // Mismatched cwd -> 409 session_directory_mismatch
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/add",
            Some(json!({
                "name": "WrongDirBot",
                "session": {
                    "kind": "existing",
                    "id": "22222222-2222-4222-8222-222222222222",
                    "runtime": "codex"
                }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "session_directory_mismatch");

        // 3. POST /bind rejects human member (422) and archived channel (409)
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/u1/bind",
            Some(json!({ "sessionId": "11111111-1111-4111-8111-111111111111" })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "human_member_bind_forbidden");

        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c_arch/member/any/bind",
            Some(json!({ "sessionId": "11111111-1111-4111-8111-111111111111" })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "channel_archived");

        // Bind new_sid into c2 too (shared across c1 & c2)
        let (st, c2_m) = json_req(
            &app,
            "POST",
            "/api/channel/c2/member",
            Some(json!({ "name": "C2Peer" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let c2_mid = c2_m["id"].as_str().unwrap().to_string();
        let (st, bound_c2) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c2/member/{c2_mid}/bind"),
            Some(json!({ "sessionId": new_sid, "runtime": "codex" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert!(bound_c2["metadata"]["room"]["id"] == "r1");

        // 4. PATCH /api/session/{id} rejects non-codex with 400 session_rename_unsupported
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "33333333-3333-4333-8333-333333333333".into(),
                    name: "Agy".into(),
                    provider: "antigravity".into(),
                    runtime: "antigravity".into(),
                    model: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();
        let (st, err) = json_req(
            &app,
            "PATCH",
            "/api/session/33333333-3333-4333-8333-333333333333",
            Some(json!({ "name": "NewName" })),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert_eq!(err["code"], "session_rename_unsupported");

        // 5. POST /api/session/{id}/close rejects query params (422) & active bindings (409)
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/session/{new_sid}/close?force=true"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) =
            json_req(&app, "POST", &format!("/api/session/{new_sid}/close"), None).await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "session_bound_elsewhere");
        assert_eq!(err["bindings"].as_array().unwrap().len(), 2);

        // 6. POST /member/{id}/close-session closes session, marks ALL bound members offline, returns ChangedMember
        let (st, closed_m) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{new_mid}/close-session"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(closed_m["id"], new_mid);
        assert_eq!(closed_m["presence"], "offline");
        assert!(closed_m["metadata"]["room"]["id"] == "r1");
        assert_eq!(
            storage
                .find_member("r1", "c2", &c2_mid)
                .await
                .unwrap()
                .unwrap()
                .presence,
            Presence::Offline
        );

        // POST /member/{id}/resume marks member available and returns ChangedMember
        let (st, resumed_m) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{new_mid}/resume"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(resumed_m["id"], new_mid);
        assert_eq!(resumed_m["presence"], "available");
        assert!(resumed_m["metadata"]["room"]["id"] == "r1");

        // Unbind both members, then POST /api/session/{id}/close succeeds with 200 closed
        let (st, _) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{new_mid}/unbind"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, _) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c2/member/{c2_mid}/unbind"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, closed_s) =
            json_req(&app, "POST", &format!("/api/session/{new_sid}/close"), None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(closed_s["status"], "closed");
        assert_eq!(
            storage
                .find_session("r1", &new_sid)
                .await
                .unwrap()
                .unwrap()
                .presence,
            Presence::Offline
        );
    }

    #[tokio::test]
    async fn phase3_unbind_member_guards_and_new_session_partial_failures() {
        use crate::ports::{BoxFuture, NoopRuntimeAdapterPort, RuntimeAdapterPort};
        use axum::body::Body;
        use axum::http::{header, Request};
        use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::sync::{Arc, Mutex};
        use tempfile::tempdir;
        use tower::ServiceExt;

        enum FailAfterCreate {
            ClosePool,
            InsertSameNameMember {
                storage: Storage,
                room_id: String,
                channel_id: String,
                name: String,
            },
        }

        struct Phase3StubAdapter {
            session_id: String,
            action: Mutex<Option<FailAfterCreate>>,
            pool_to_close: Mutex<Option<DbPool>>,
        }

        impl RuntimeAdapterPort for Phase3StubAdapter {
            fn list_models<'a>(
                &'a self,
                runtime: &'a str,
                session_id: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_models(runtime, session_id)
            }

            fn list_sessions<'a>(
                &'a self,
                runtime: &'a str,
                cwd: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.list_sessions(runtime, cwd)
            }

            fn create_session<'a>(
                &'a self,
                runtime: &'a str,
                cwd: &'a str,
                model: Option<&'a str>,
                _reasoning_effort: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                let sid = self.session_id.clone();
                let rt = runtime.to_string();
                let cwd_s = cwd.to_string();
                let mdl = model.unwrap_or("gpt-5.4").to_string();
                let action = self.action.lock().unwrap().take();
                let pool_opt = self.pool_to_close.lock().unwrap().take();
                Box::pin(async move {
                    if let Some(act) = action {
                        match act {
                            FailAfterCreate::ClosePool => {
                                if let Some(DbPool::Sqlite(p)) = pool_opt {
                                    p.close().await;
                                }
                            }
                            FailAfterCreate::InsertSameNameMember {
                                storage,
                                room_id,
                                channel_id,
                                name,
                            } => {
                                storage
                                    .insert_member(
                                        &room_id,
                                        &channel_id,
                                        &Member {
                                            id: "m-race-dup".into(),
                                            kind: MemberKind::Agent,
                                            session_id: None,
                                            group_id: None,
                                            name,
                                            initials: "RD".into(),
                                            presence: Presence::Unknown,
                                            activity: "未绑定会话".into(),
                                            activity_source: "member".into(),
                                            observed_at: Some(Utc::now()),
                                            deleted_at: None,
                                        },
                                    )
                                    .await
                                    .unwrap();
                            }
                        }
                    }
                    Ok(json!({
                        "id": sid,
                        "provider": "openai",
                        "runtime": rt,
                        "name": "Created Session",
                        "status": "idle",
                        "model": mdl,
                        "cwd": cwd_s,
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
        let db = dir.path().join("phase3_members.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();
        let ws = dir.path().to_string_lossy().to_string();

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
            })
            .await
            .unwrap();
        for (cid, name, is_def, status) in [
            ("c1", "default", true, ChannelStatus::Active),
            ("c_arch", "arch", false, ChannelStatus::Archived),
        ] {
            storage
                .insert_channel(&Channel {
                    id: cid.into(),
                    room_id: "r1".into(),
                    name: name.into(),
                    description: String::new(),
                    working_path: ws.clone(),
                    is_default: is_def,
                    status,
                    workspace_kind: WorkspaceKind::Existing,
                    branch: None,
                    base_branch: None,
                    base_commit: None,
                    created_at: Some(now),
                    archived_at: (status == ChannelStatus::Archived).then_some(now),
                })
                .await
                .unwrap();
        }

        storage
            .upsert_session(
                "r1",
                &Session {
                    id: "sess-bound".into(),
                    name: "Bound".into(),
                    provider: "openai".into(),
                    runtime: "codex".into(),
                    model: Some("gpt-5.4".into()),
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
        for (cid, mid, kind, sid, name) in [
            ("c1", "m-human", MemberKind::Human, None, "用户"),
            ("c1", "m-unbound", MemberKind::Agent, None, "IdleBot"),
            (
                "c1",
                "m-bound",
                MemberKind::Agent,
                Some("sess-bound".to_string()),
                "BoundBot",
            ),
            (
                "c_arch",
                "m-arch-bound",
                MemberKind::Agent,
                Some("sess-bound".to_string()),
                "ArchBot",
            ),
        ] {
            storage
                .insert_member(
                    "r1",
                    cid,
                    &Member {
                        id: mid.into(),
                        kind,
                        session_id: sid,
                        group_id: None,
                        name: name.into(),
                        initials: "MB".into(),
                        presence: Presence::Available,
                        activity: "空闲".into(),
                        activity_source: "codex".into(),
                        observed_at: Some(now),
                        deleted_at: None,
                    },
                )
                .await
                .unwrap();
        }

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();
        let app = crate::build_app(state);

        let json_req = |app: &Router, method: &str, uri: &str, body: Option<Value>| {
            let app = app.clone();
            let method = method.to_string();
            let uri = uri.to_string();
            async move {
                let mut builder = Request::builder().method(method.as_str()).uri(&uri);
                let req = if let Some(b) = body {
                    builder = builder.header(header::CONTENT_TYPE, "application/json");
                    builder.body(Body::from(b.to_string())).unwrap()
                } else {
                    builder.body(Body::empty()).unwrap()
                };
                let resp = app.oneshot(req).await.unwrap();
                let st = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let val: Value = serde_json::from_slice(&bytes).unwrap_or(json!({}));
                (st, val)
            }
        };

        // 1. unbind guards & ChangedMember contract
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c_arch/member/m-arch-bound/unbind",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "channel_archived");

        let (st, err) = json_req(&app, "POST", "/api/channel/c1/member/m-human/unbind", None).await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "human_member_unbind_forbidden");

        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/m-unbound/unbind",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "member_not_bound");

        let before_events = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap()
            .len();
        let (st, unbound) =
            json_req(&app, "POST", "/api/channel/c1/member/m-bound/unbind", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(unbound["id"], "m-bound");
        assert!(unbound["sessionId"].is_null());
        assert_eq!(unbound["presence"], "unknown");
        assert_eq!(unbound["activity"], "未绑定会话");
        assert_eq!(unbound["activitySource"], "member");
        assert!(unbound["observedAt"].as_str().is_some());
        assert_eq!(unbound["metadata"]["room"]["id"], "r1");
        let after_events = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap()
            .len();
        assert!(after_events > before_events);

        // Second unbind on the now-unbound member must return 409 member_not_bound
        let (st, err) = json_req(&app, "POST", "/api/channel/c1/member/m-bound/unbind", None).await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "member_not_bound");

        // 2. interrupt & GET/PATCH model archived + human/unbound guards
        for (method, uri, body) in [
            (
                "POST",
                "/api/channel/c_arch/member/m-arch-bound/interrupt",
                None,
            ),
            ("GET", "/api/channel/c_arch/member/m-arch-bound/model", None),
            (
                "PATCH",
                "/api/channel/c_arch/member/m-arch-bound/model",
                Some(json!({ "model": "gpt-5.4" })),
            ),
        ] {
            let (st, err) = json_req(&app, method, uri, body).await;
            assert_eq!(st, StatusCode::CONFLICT, "{method} {uri}");
            assert_eq!(err["code"], "channel_archived", "{method} {uri}");
        }

        for mid in ["m-human", "m-unbound"] {
            let (st, err) = json_req(
                &app,
                "POST",
                &format!("/api/channel/c1/member/{mid}/interrupt"),
                None,
            )
            .await;
            assert_eq!(st, StatusCode::CONFLICT);
            assert_eq!(err["code"], "member_interrupt_unsupported");

            let (st, err) = json_req(
                &app,
                "GET",
                &format!("/api/channel/c1/member/{mid}/model"),
                None,
            )
            .await;
            assert_eq!(st, StatusCode::CONFLICT);
            assert_eq!(err["code"], "member_model_unsupported");

            let (st, err) = json_req(
                &app,
                "PATCH",
                &format!("/api/channel/c1/member/{mid}/model"),
                Some(json!({ "model": "gpt-5.4" })),
            )
            .await;
            assert_eq!(st, StatusCode::CONFLICT);
            assert_eq!(err["code"], "member_model_unsupported");
        }

        // 3a. add_member (kind=new) insert_member failure -> 503 member_add_failed (outcome=partial)
        let adapter_insert_fail = Arc::new(Phase3StubAdapter {
            session_id: "55555555-5555-4555-8555-555555555555".into(),
            action: Mutex::new(Some(FailAfterCreate::InsertSameNameMember {
                storage: storage.clone(),
                room_id: "r1".into(),
                channel_id: "c1".into(),
                name: "RaceBot".into(),
            })),
            pool_to_close: Mutex::new(None),
        });
        let state_insert_fail = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap()
        .with_runtime_adapter(adapter_insert_fail);
        let app_insert_fail = crate::build_app(state_insert_fail);
        let (st, err) = json_req(
            &app_insert_fail,
            "POST",
            "/api/channel/c1/member/add",
            Some(json!({
                "name": "RaceBot",
                "session": { "kind": "new", "model": "gpt-5.4", "runtime": "codex" },
            })),
        )
        .await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(err["code"], "member_add_failed");
        assert_eq!(err["outcome"], "partial");
        assert_eq!(err["sessionId"], "55555555-5555-4555-8555-555555555555");

        // 3b. add_member (kind=new) upsert_session failure -> 503 member_add_failed (outcome=partial)
        let db2 = dir.path().join("phase3_upsert_fail.db");
        let pool2 = open_sqlite_pool(Some(&db2), 5000, 4).await.unwrap();
        migrate_sqlite(&pool2).await.unwrap();
        let storage2 = Storage::new(DbPool::Sqlite(pool2.clone()));
        storage2
            .insert_room(&Room {
                id: "r2".into(),
                name: "room2".into(),
                workspace_path: ws.clone(),
                raw_workspace_path: ws.clone(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage2
            .insert_channel(&Channel {
                id: "c2".into(),
                room_id: "r2".into(),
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
        let adapter_upsert_fail = Arc::new(Phase3StubAdapter {
            session_id: "66666666-6666-4666-8666-666666666666".into(),
            action: Mutex::new(Some(FailAfterCreate::ClosePool)),
            pool_to_close: Mutex::new(Some(DbPool::Sqlite(pool2))),
        });
        let state_upsert_fail = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage2,
        )
        .unwrap()
        .with_runtime_adapter(adapter_upsert_fail);
        let app_upsert_fail = crate::build_app(state_upsert_fail);
        let (st, err) = json_req(
            &app_upsert_fail,
            "POST",
            "/api/channel/c2/member/add",
            Some(json!({
                "name": "UpsertFailBot",
                "session": { "kind": "new", "model": "gpt-5.4", "runtime": "codex" },
            })),
        )
        .await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(err["code"], "member_add_failed");
        assert_eq!(err["outcome"], "partial");
        assert_eq!(err["sessionId"], "66666666-6666-4666-8666-666666666666");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn symlink_workspace_paths_match_for_candidates_add_existing_and_bind_member() {
        use crate::ports::{BoxFuture, NoopRuntimeAdapterPort, RuntimeAdapterPort};
        use conflua_domain::models::{Channel, ChannelStatus, Room, Session, WorkspaceKind};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::os::unix::fs::symlink;
        use std::sync::{Arc, Mutex};
        use tempfile::tempdir;

        #[derive(Default)]
        struct CandidateMockAdapter {
            sessions: Mutex<Vec<Value>>,
        }

        impl RuntimeAdapterPort for CandidateMockAdapter {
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
                let items = self.sessions.lock().unwrap().clone();
                Box::pin(async move { Ok(Value::Array(items)) })
            }

            fn create_session<'a>(
                &'a self,
                runtime: &'a str,
                cwd: &'a str,
                model: Option<&'a str>,
                effort: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                NoopRuntimeAdapterPort.create_session(runtime, cwd, model, effort)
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
        let real_ws = dir.path().join("real-workspace");
        let link_ws = dir.path().join("link-workspace");
        let other_ws = dir.path().join("other-workspace");
        std::fs::create_dir_all(&real_ws).unwrap();
        std::fs::create_dir_all(&other_ws).unwrap();
        symlink(&real_ws, &link_ws).unwrap();

        let canonical_ws = std::fs::canonicalize(&real_ws)
            .unwrap()
            .to_string_lossy()
            .to_string();
        let link_ws_str = link_ws.to_string_lossy().to_string();
        let other_ws_str = std::fs::canonicalize(&other_ws)
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert_ne!(
            normalize_workspace_identity(&link_ws_str),
            normalize_workspace_identity(&canonical_ws),
            "test requires distinct lexical paths pointing to the same canonical directory"
        );

        let db = dir.path().join("symlink_match.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r_link".into(),
                name: "symlink-room".into(),
                workspace_path: link_ws_str.clone(),
                raw_workspace_path: link_ws_str.clone(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c_link".into(),
                room_id: "r_link".into(),
                name: "default".into(),
                description: String::new(),
                working_path: link_ws_str.clone(),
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

        // Also seed a second room using the canonical path to exercise `add_member`'s
        // stored_global fallback path when the session is absent from runtime candidates.
        storage
            .insert_room(&Room {
                id: "r_canon".into(),
                name: "canonical-room".into(),
                workspace_path: canonical_ws.clone(),
                raw_workspace_path: canonical_ws.clone(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .upsert_session(
                "r_canon",
                &Session {
                    id: "33333333-3333-4333-8333-333333333333".into(),
                    name: "Stored Canonical Session".into(),
                    provider: "openai".into(),
                    runtime: "codex".into(),
                    model: Some("gpt-5.4".into()),
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();

        let adapter = Arc::new(CandidateMockAdapter::default());
        adapter.sessions.lock().unwrap().extend([
            json!({
                "id": "11111111-1111-4111-8111-111111111111",
                "provider": "openai",
                "runtime": "codex",
                "name": "Canonical Add Session",
                "status": "idle",
                "archived": false,
                "model": "gpt-5.4",
                "cwd": canonical_ws,
            }),
            json!({
                "id": "22222222-2222-4222-8222-222222222222",
                "provider": "openai",
                "runtime": "codex",
                "name": "Canonical Bind Session",
                "status": "idle",
                "archived": false,
                "model": "gpt-5.4",
                "cwd": canonical_ws,
            }),
            json!({
                "id": "44444444-4444-4444-8444-444444444444",
                "provider": "openai",
                "runtime": "codex",
                "name": "Different Dir Session",
                "status": "idle",
                "archived": false,
                "model": "gpt-5.4",
                "cwd": other_ws_str,
            }),
        ]);

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap()
        .with_runtime_adapter(adapter);
        let app = crate::build_app(state);

        // 1. Candidate listing keeps symlink-equivalent canonical sessions and filters out true mismatches.
        let (st, candidates) = json_req(
            &app,
            "GET",
            "/api/channel/c_link/session?runtime=codex",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let cand_ids: Vec<&str> = candidates
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.get("id").and_then(Value::as_str))
            .collect();
        assert!(cand_ids.contains(&"11111111-1111-4111-8111-111111111111"));
        assert!(cand_ids.contains(&"22222222-2222-4222-8222-222222222222"));
        assert!(!cand_ids.contains(&"44444444-4444-4444-8444-444444444444"));

        // 2. add_member(existing) with runtime candidate canonical cwd -> 201 Created.
        let (st, added) = json_req(
            &app,
            "POST",
            "/api/channel/c_link/member/add",
            Some(json!({
                "name": "SymlinkAddBot",
                "session": {
                    "kind": "existing",
                    "id": "11111111-1111-4111-8111-111111111111",
                    "runtime": "codex"
                }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "unexpected response: {added}");
        assert_eq!(added["sessionId"], "11111111-1111-4111-8111-111111111111");

        // 3. add_member(existing) via stored_global canonical workspace_path -> 201 Created.
        let (st, added_stored) = json_req(
            &app,
            "POST",
            "/api/channel/c_link/member/add",
            Some(json!({
                "name": "SymlinkStoredBot",
                "session": {
                    "kind": "existing",
                    "id": "33333333-3333-4333-8333-333333333333",
                    "runtime": "codex"
                }
            })),
        )
        .await;
        assert_eq!(
            st,
            StatusCode::CREATED,
            "unexpected response: {added_stored}"
        );
        assert_eq!(
            added_stored["sessionId"],
            "33333333-3333-4333-8333-333333333333"
        );

        // 4. bind_member with runtime candidate canonical cwd -> 201 Created.
        let (st, created_member) = json_req(
            &app,
            "POST",
            "/api/channel/c_link/member",
            Some(json!({ "name": "SymlinkBindBot" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let bind_mid = created_member["id"].as_str().unwrap().to_string();
        let (st, bound) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c_link/member/{bind_mid}/bind"),
            Some(json!({
                "sessionId": "22222222-2222-4222-8222-222222222222",
                "runtime": "codex"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "unexpected response: {bound}");
        assert_eq!(bound["sessionId"], "22222222-2222-4222-8222-222222222222");

        // 5. Truly different directory STILL strictly returns 409 session_directory_mismatch
        //    for both add_member(existing) and bind_member.
        let (st, err_add) = json_req(
            &app,
            "POST",
            "/api/channel/c_link/member/add",
            Some(json!({
                "name": "OtherDirAddBot",
                "session": {
                    "kind": "existing",
                    "id": "44444444-4444-4444-8444-444444444444",
                    "runtime": "codex"
                }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err_add["code"], "session_directory_mismatch");

        let (st, other_member) = json_req(
            &app,
            "POST",
            "/api/channel/c_link/member",
            Some(json!({ "name": "OtherDirBindBot" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let other_mid = other_member["id"].as_str().unwrap().to_string();
        let (st, err_bind) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c_link/member/{other_mid}/bind"),
            Some(json!({
                "sessionId": "44444444-4444-4444-8444-444444444444",
                "runtime": "codex"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err_bind["code"], "session_directory_mismatch");
    }

    #[tokio::test]
    async fn get_session_hits_unbound_runtime_falls_back_to_db_and_validates_runtime_query() {
        use crate::ports::{BoxFuture, RuntimeAdapterPort};
        use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::sync::{Arc, Mutex};

        #[derive(Default)]
        struct LookupMockAdapter {
            sessions: Mutex<Vec<Value>>,
        }

        impl RuntimeAdapterPort for LookupMockAdapter {
            fn list_models<'a>(
                &'a self,
                _runtime: &'a str,
                _session_id: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!([])) })
            }
            fn list_session_models<'a>(
                &'a self,
                _runtime: &'a str,
                _include_all: bool,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!([])) })
            }
            fn list_sessions<'a>(
                &'a self,
                _runtime: &'a str,
                _cwd: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!([])) })
            }
            fn find_session<'a>(
                &'a self,
                session_id: &'a str,
                runtime: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
                let rows = self.sessions.lock().unwrap().clone();
                let target_id = session_id.to_string();
                let target_rt = runtime.map(ToOwned::to_owned);
                Box::pin(async move {
                    let found = rows.into_iter().find(|row| {
                        let id_ok = row
                            .get("id")
                            .and_then(Value::as_str)
                            .is_some_and(|id| id.eq_ignore_ascii_case(&target_id));
                        if !id_ok {
                            return false;
                        }
                        match target_rt.as_deref() {
                            Some(rt) => row
                                .get("runtime")
                                .and_then(Value::as_str)
                                .unwrap_or("codex")
                                .eq_ignore_ascii_case(rt),
                            None => true,
                        }
                    });
                    Ok(found)
                })
            }
            fn create_session<'a>(
                &'a self,
                _runtime: &'a str,
                _cwd: &'a str,
                _model: Option<&'a str>,
                _effort: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn resume_session<'a>(
                &'a self,
                _session_id: &'a str,
                _cwd: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn interrupt_session<'a>(
                &'a self,
                _session_id: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn close_session<'a>(
                &'a self,
                _session_id: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn update_session_model<'a>(
                &'a self,
                _session_id: &'a str,
                _model: Option<&'a str>,
                _effort: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!({})) })
            }
            fn list_member_mcp<'a>(
                &'a self,
                _session_id: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!([])) })
            }
            fn list_channel_skills<'a>(
                &'a self,
                _cwd: &'a str,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                Box::pin(async { Ok(json!([])) })
            }
            fn apply_codex_proxy<'a>(&'a self) -> BoxFuture<'a, Result<(), DomainError>> {
                Box::pin(async { Ok(()) })
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("get_session.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();
        let ws = dir.path().join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        let ws_str = ws.to_string_lossy().to_string();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room1".into(),
                workspace_path: ws_str.clone(),
                raw_workspace_path: ws_str.clone(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: ws_str.clone(),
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

        let db_only_sid = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
        storage
            .upsert_session(
                "r1",
                &Session {
                    id: db_only_sid.into(),
                    name: "Stored Antigravity".into(),
                    provider: "antigravity".into(),
                    runtime: "antigravity".into(),
                    model: Some("gemini-3-pro".into()),
                    presence: Presence::Offline,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();

        let live_unbound_sid = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let adapter = Arc::new(LookupMockAdapter::default());
        adapter.sessions.lock().unwrap().push(json!({
            "id": live_unbound_sid,
            "provider": "openai",
            "runtime": "codex",
            "name": "Fresh Unbound Codex",
            "status": "idle",
            "archived": false,
            "model": "gpt-5.4",
            "reasoningEffort": "high",
            "cwd": ws_str,
            "updatedAt": "2026-12-29T12:00:00Z",
        }));

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap()
        .with_runtime_adapter(adapter);
        let app = crate::build_app(state);

        // 1. Live unbound session not in DB -> 200 OK with full SessionSnapshot fields.
        let (st, snap) = json_req(
            &app,
            "GET",
            &format!("/api/session/{live_unbound_sid}"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "unexpected response: {snap}");
        assert_eq!(snap["id"], live_unbound_sid);
        assert_eq!(snap["provider"], "openai");
        assert_eq!(snap["runtime"], "codex");
        assert_eq!(snap["name"], "Fresh Unbound Codex");
        assert_eq!(snap["status"], "idle");
        assert_eq!(snap["archived"], false);
        assert_eq!(snap["model"], "gpt-5.4");
        assert_eq!(snap["reasoningEffort"], "high");
        assert_eq!(snap["cwd"], ws_str);
        assert_eq!(snap["presence"], "available");
        assert_eq!(snap["observedAt"], "2026-12-29T12:00:00Z");
        assert_eq!(snap["usable"], true);
        assert_eq!(snap["canRename"], true);

        // 2. Explicit matching ?runtime=codex -> 200 OK; mismatched ?runtime=claude -> 404.
        let (st, snap_rt) = json_req(
            &app,
            "GET",
            &format!("/api/session/{live_unbound_sid}?runtime=codex"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(snap_rt["id"], live_unbound_sid);

        let (st, err_mismatch) = json_req(
            &app,
            "GET",
            &format!("/api/session/{live_unbound_sid}?runtime=claude"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err_mismatch["code"], "session_not_found");

        // 3. Invalid ?runtime=bogus and empty ?runtime= -> 422 validation_error.
        let (st, err_bogus) = json_req(
            &app,
            "GET",
            &format!("/api/session/{live_unbound_sid}?runtime=bogus"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err_bogus["code"], "validation_error");

        let (st, err_blank) = json_req(
            &app,
            "GET",
            &format!("/api/session/{live_unbound_sid}?runtime="),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err_blank["code"], "validation_error");

        // 4. DB fallback when runtime returns Ok(None), respecting ?runtime= filter.
        let (st, db_snap) =
            json_req(&app, "GET", &format!("/api/session/{db_only_sid}"), None).await;
        assert_eq!(st, StatusCode::OK, "unexpected response: {db_snap}");
        assert_eq!(db_snap["id"], db_only_sid);
        assert_eq!(db_snap["runtime"], "antigravity");
        assert_eq!(db_snap["status"], "offline");
        assert_eq!(db_snap["presence"], "offline");
        assert_eq!(db_snap["usable"], true);
        assert_eq!(db_snap["canRename"], false);
        assert!(!db_snap["observedAt"].is_null());

        let (st, db_rt_mismatch) = json_req(
            &app,
            "GET",
            &format!("/api/session/{db_only_sid}?runtime=codex"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(db_rt_mismatch["code"], "session_not_found");

        // 5. Missing session -> 404 session_not_found.
        let (st, err_missing) = json_req(
            &app,
            "GET",
            "/api/session/cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err_missing["code"], "session_not_found");
    }

    #[tokio::test]
    async fn member_and_group_dtos_reject_unknown_fields_with_422() {
        use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("dto_strict.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();
        let ws = dir.path().join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        let ws_str = ws.to_string_lossy().to_string();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room1".into(),
                workspace_path: ws_str.clone(),
                raw_workspace_path: ws_str.clone(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "default".into(),
                description: String::new(),
                working_path: ws_str.clone(),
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

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        // Seed one valid group & member for PATCH / bind / context checks.
        let (st, group) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/group",
            Some(json!({ "name": "Alpha" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let gid = group["id"].as_str().unwrap().to_string();

        let (st, member) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member",
            Some(json!({ "name": "StrictBot" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let mid = member["id"].as_str().unwrap().to_string();

        // 1. UpdateGroupBody rejects unknown field `parentId` with 422 validation_error.
        let (st, err) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/c1/member/group/{gid}"),
            Some(json!({ "parentId": gid })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // 2. CreateGroupBody rejects unknown field.
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/group",
            Some(json!({ "name": "Beta", "parentId": gid })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // 3. CreateMemberBody rejects unknown field.
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member",
            Some(json!({ "name": "OtherBot", "unknownField": 123 })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // 4. BindMemberBody rejects unknown field.
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{mid}/bind"),
            Some(json!({ "sessionId": "11111111-1111-4111-8111-111111111111", "extra": true })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // 5. ContextBody rejects unknown field.
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c1/member/{mid}/context"),
            Some(json!({ "limit": 10, "unknownCursor": 1 })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // 6. CreateSessionBody rejects unknown field.
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/session",
            Some(json!({ "cwd": ws_str, "model": "gpt-5.4", "unknownFlag": true })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");
    }
}
