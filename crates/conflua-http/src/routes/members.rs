use axum::body::Bytes;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderValue, StatusCode};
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
use conflua_storage::MessageFilter;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::error::{deserialize_some, get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateGroupBody {
    name: String,
    parent_group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateGroupBody {
    name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    parent_group_id: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateMemberBody {
    name: String,
    group_id: Option<String>,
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
#[serde(rename_all = "camelCase")]
struct BindMemberBody {
    session_id: String,
    runtime: Option<String>,
    provider: Option<String>,
    name: Option<String>,
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContextBody {
    message_id: Option<String>,
    message_seq: Option<i64>,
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
struct RuntimeQuery {
    #[serde(default = "default_codex")]
    runtime: String,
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
    let name = body.name.trim();
    if name.is_empty() {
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
        .map_err(|e| AppError::new(e, rid))?;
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
        if trimmed.is_empty() {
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
        .map_err(|e| AppError::new(e, rid))?;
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
    let room = state.storage.get_room(room_id).await?;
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

async fn rename_codex_session_for_member(
    state: &AppState,
    room_id: &str,
    session_id: &str,
    new_name: &str,
) -> Result<(), SessionRenameErr> {
    use conflua_runtimes::codex::rpc::CodexStdioClient;
    use conflua_runtimes::process::https_proxy_overrides;
    use conflua_runtimes::traits::RuntimeError;
    use std::time::Duration;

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

    let prefs = state.preferences.load().unwrap_or_default();
    let codex_prefs = prefs.agents.and_then(|a| a.codex);
    let codex_path = codex_prefs
        .as_ref()
        .and_then(|c| c.path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("codex")
        .to_string();
    let proxy = codex_prefs
        .as_ref()
        .and_then(|c| c.https_proxy.as_deref())
        .map(str::trim)
        .unwrap_or("");
    let env = https_proxy_overrides(proxy);
    let env_opt = (!env.is_empty()).then_some(&env);
    let command = vec![
        codex_path,
        "app-server".to_string(),
        "--listen".to_string(),
        "stdio://".to_string(),
    ];

    let client = CodexStdioClient::spawn(&command, Duration::from_secs(15), env_opt, None)
        .await
        .map_err(|_| {
            SessionRenameErr::Unavailable("无法连接 Codex 共享 daemon，请稍后重试".into())
        })?;

    let rpc_result = async {
        client
            .call(
                "initialize",
                json!({
                    "clientInfo": {
                        "name": "conflua",
                        "version": state.config.version,
                    }
                }),
            )
            .await?;
        client.notify("initialized", json!({})).await?;
        client
            .call(
                "thread/name/set",
                json!({ "threadId": session_id, "name": new_name }),
            )
            .await?;
        client
            .call(
                "thread/read",
                json!({ "threadId": session_id, "includeTurns": false }),
            )
            .await
    }
    .await;
    client.close().await;

    let read_payload = match rpc_result {
        Ok(val) => val,
        Err(RuntimeError::RpcRejected { code, message, .. }) => {
            let detail = message.to_ascii_lowercase();
            if code != -32601
                && [
                    "not found",
                    "no rollout found",
                    "unknown thread",
                    "does not exist",
                ]
                .iter()
                .any(|tok| detail.contains(tok))
            {
                return Err(SessionRenameErr::NotFound("会话不存在或无法查询".into()));
            }
            return Err(SessionRenameErr::Rejected("Codex 拒绝修改会话名称".into()));
        }
        Err(_) => {
            return Err(SessionRenameErr::Unavailable(
                "无法连接 Codex 共享 daemon，请稍后重试".into(),
            ));
        }
    };

    let thread = read_payload.get("thread").unwrap_or(&read_payload);
    let returned_id = thread.get("id").and_then(Value::as_str).unwrap_or("");
    if !returned_id.is_empty() && !returned_id.eq_ignore_ascii_case(session_id) {
        return Err(SessionRenameErr::Unavailable(
            "无法连接 Codex 共享 daemon，请稍后重试".into(),
        ));
    }
    let returned_name = thread
        .get("name")
        .or_else(|| thread.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if returned_name != new_name {
        return Err(SessionRenameErr::Rejected(
            "Codex 未确认会话的新名称".into(),
        ));
    }

    let _ = state
        .storage
        .update_session_name_globally(session_id, new_name, Utc::now())
        .await;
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

async fn bind_member(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<BindMemberBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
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
    let now = Utc::now();
    if state
        .storage
        .find_session(&ch.room_id, &body.session_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?
        .is_none()
    {
        let rt = body
            .runtime
            .as_deref()
            .and_then(|r| match r.trim().to_ascii_lowercase().as_str() {
                "antigravity" | "agy" => Some(AgentRuntime::Antigravity),
                "grok" => Some(AgentRuntime::Grok),
                "claude" | "claude-code" => Some(AgentRuntime::Claude),
                "codex" => Some(AgentRuntime::Codex),
                _ => None,
            })
            .unwrap_or(AgentRuntime::Codex);
        let provider = body
            .provider
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| rt.as_str().to_string());
        let name = body
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| body.session_id.clone());
        state
            .storage
            .upsert_session(
                &ch.room_id,
                &Session {
                    id: body.session_id.clone(),
                    name,
                    provider,
                    runtime: rt.as_str().to_string(),
                    presence: Presence::Available,
                    model: body.model,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let bound_runtime = state
        .storage
        .find_session(&ch.room_id, &body.session_id)
        .await
        .ok()
        .flatten()
        .map(|s| s.runtime)
        .unwrap_or_else(|| "codex".to_string());
    state
        .runtime_adapter
        .remember_session_runtime(&body.session_id, &bound_runtime);
    member.session_id = Some(body.session_id);
    member.presence = Presence::Available;
    member.observed_at = Some(now);
    state
        .storage
        .update_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(member).into_response())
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
    member.session_id = None;
    member.presence = Presence::Unknown;
    member.observed_at = Some(Utc::now());
    state
        .storage
        .update_member(&ch.room_id, &ch.id, &member)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(member).into_response())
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
#[serde(rename_all = "camelCase")]
struct CreateSessionBody {
    runtime: String,
    #[serde(alias = "cwd")]
    working_path: String,
    model: Option<String>,
    reasoning_effort: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateSessionModelBody {
    session_id: Option<String>,
    model: Option<String>,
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
) -> Result<ResolvedMemberSession, AppError> {
    let ch = state
        .storage
        .get_channel(channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.to_string()))?;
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
    let sid = member.session_id.ok_or_else(|| {
        AppError::new(
            DomainError::invalid_input("member_not_bound", "成员未绑定会话"),
            rid.to_string(),
        )
    })?;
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
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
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
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
    let res = state
        .runtime_adapter
        .resume_session(&resolved.session_id, &resolved.cwd)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(res).into_response())
}

async fn member_close_session(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
    let res = state
        .runtime_adapter
        .close_session(&resolved.session_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(res).into_response())
}

async fn member_get_models(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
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
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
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
    let resolved = resolve_member_session(&state, &channel_id, &member_id, &rid).await?;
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
    let created = state
        .runtime_adapter
        .create_session(
            &body.runtime,
            &body.working_path,
            body.model.as_deref(),
            body.reasoning_effort.as_deref(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

async fn patch_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateSessionModelBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    remember_runtime_from_storage(&state, &session_id).await;
    let updated = state
        .runtime_adapter
        .update_session_model(
            &session_id,
            body.model.as_deref(),
            body.reasoning_effort.as_deref(),
        )
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(updated).into_response())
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

async fn get_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if let Ok(rooms) = state.storage.list_rooms().await {
        for room in rooms {
            if let Ok(Some(sess)) = state.storage.find_session(&room.id, &session_id).await {
                let status = match sess.presence {
                    Presence::Busy => "active",
                    Presence::Available => "idle",
                    Presence::Offline => "offline",
                    Presence::Unknown => "unavailable",
                };
                return Ok(Json(json!({
                    "id": sess.id,
                    "provider": sess.provider,
                    "runtime": sess.runtime,
                    "name": sess.name,
                    "status": status,
                    "archived": false,
                    "model": sess.model,
                    "reasoningEffort": serde_json::Value::Null,
                    "cwd": room.workspace_path,
                    "usable": status != "unavailable",
                    "canRename": sess.can_rename,
                }))
                .into_response());
            }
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
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    remember_runtime_from_storage(&state, &session_id).await;
    let result = state
        .runtime_adapter
        .close_session(&session_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(result).into_response())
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
        .route("/channel/{channel_id}/member/add", post(create_member))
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
        assert_eq!(st, StatusCode::OK);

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
        assert_eq!(st, StatusCode::OK);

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
        assert_eq!(st, StatusCode::OK);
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
}
