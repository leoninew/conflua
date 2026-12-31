use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::models::{
    canonical_session_id, validate_group_parent, validate_member_tree, validate_reference_id,
    AgentRuntime, HostingMode, Member, MemberContextQuery, MemberGroup, MemberKind, Message,
    Presence, Session,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::repo::member_ops::normalize_workspace_identity;
use conflua_storage::MessageFilter;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::error::{
    deserialize_some, get_req_id, project_messages_images, validate_caller_session, AppError,
    AppResult, ImagePathMode, JsonBody, OptionalJsonBody, QueryParams, RequestId,
};
use crate::state::AppState;

use sessions::remember_runtime_from_storage;

/// Compare two workspace paths, tolerating OS symlink aliases (e.g. macOS `/tmp` vs `/private/tmp`).
///
/// Fast pure-string check avoids blocking I/O when normalized paths already match; only falls back
/// to `std::fs::canonicalize` inside `tokio::task::spawn_blocking` on mismatch.
pub(super) async fn workspace_paths_match(left: &str, right: &str) -> bool {
    let left_trimmed = left.trim();
    let right_trimmed = right.trim();
    if left_trimmed.is_empty() || right_trimmed.is_empty() {
        return false;
    }
    if normalize_workspace_identity(left_trimmed) == normalize_workspace_identity(right_trimmed) {
        return true;
    }
    let left_owned = left_trimmed.to_string();
    let right_owned = right_trimmed.to_string();
    tokio::task::spawn_blocking(move || {
        match (
            std::fs::canonicalize(&left_owned),
            std::fs::canonicalize(&right_owned),
        ) {
            (Ok(a), Ok(b)) => {
                a == b
                    || normalize_workspace_identity(&a.to_string_lossy())
                        == normalize_workspace_identity(&b.to_string_lossy())
            }
            _ => false,
        }
    })
    .await
    .unwrap_or(false)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateGroupBody {
    name: String,
    #[serde(default, alias = "parent_group_id")]
    parent_group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateGroupBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_some",
        alias = "parent_group_id"
    )]
    parent_group_id: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateMemberBody {
    name: String,
    #[serde(default, alias = "group_id")]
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
        #[serde(default, alias = "hosting_mode")]
        hosting_mode: Option<HostingMode>,
    },
    #[serde(rename_all = "camelCase")]
    New {
        model: String,
        #[serde(default = "default_codex")]
        runtime: String,
        #[serde(default, alias = "reasoning_effort")]
        reasoning_effort: Option<String>,
        #[serde(default, alias = "hosting_mode")]
        hosting_mode: Option<HostingMode>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AddMemberBody {
    name: String,
    #[serde(default, alias = "group_id")]
    group_id: Option<String>,
    #[serde(default, alias = "hosting_mode")]
    hosting_mode: Option<HostingMode>,
    session: AddMemberSessionBody,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RenameSessionBody {
    pub(super) name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateMemberBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some", alias = "group_id")]
    group_id: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "deserialize_some",
        alias = "target_channel_id"
    )]
    target_channel_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some", alias = "session_name")]
    session_name: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some", alias = "hosting_mode")]
    hosting_mode: Option<Option<HostingMode>>,
}

#[derive(Debug, Deserialize)]
struct DeleteGroupQuery {
    #[serde(default, alias = "confirmContents")]
    confirm_contents: bool,
    #[serde(default = "default_true", alias = "closeSession")]
    close_session: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RemoveMemberBody {
    #[serde(default = "default_true", alias = "close_session")]
    close_session: bool,
    #[serde(default, alias = "expected_session_id")]
    expected_session_id: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BindMemberBody {
    #[serde(alias = "session_id")]
    session_id: String,
    #[serde(default)]
    runtime: Option<String>,
    #[serde(default, alias = "hosting_mode")]
    hosting_mode: Option<HostingMode>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContextBody {
    #[serde(default, alias = "message_id")]
    message_id: Option<String>,
    #[serde(default, alias = "message_seq")]
    message_seq: Option<i64>,
    #[serde(default)]
    keyword: Option<String>,
    #[serde(default, alias = "before_seq")]
    before_seq: Option<i64>,
    #[serde(default, alias = "after_seq")]
    after_seq: Option<i64>,
    #[serde(default = "default_limit_50")]
    limit: i64,
}

fn default_limit_50() -> i64 {
    50
}

#[derive(Debug, Deserialize)]
pub(super) struct RuntimeQuery {
    #[serde(default = "default_codex")]
    pub(super) runtime: String,
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct GetSessionQuery {
    #[serde(default)]
    pub(super) runtime: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SessionModelsQuery {
    #[serde(default = "default_codex")]
    pub(super) runtime: String,
    #[serde(default)]
    pub(super) all: bool,
}

pub(super) fn default_codex() -> String {
    "codex".to_string()
}

fn member_group_node_json(group: &MemberGroup) -> Value {
    json!({
        "id": group.id,
        "name": group.name,
        "parentGroupId": group.parent_group_id,
    })
}

fn validate_group_name_input(raw: &str) -> Result<String, DomainError> {
    if raw.contains('\0') {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if !(1..=80).contains(&len) {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_optional_reference_id(raw: Option<String>) -> Result<Option<String>, DomainError> {
    raw.map(|v| validate_reference_id(&v)).transpose()
}

fn context_message_json(msg: &Message) -> Value {
    json!({
        "id": msg.id,
        "seq": msg.seq,
        "senderId": msg.sender_id,
        "senderName": msg.sender_name,
        "content": msg.content,
        "capabilities": msg.capabilities,
        "mentionedMemberIds": msg.mentioned_member_ids,
        "mentionedGroupIds": msg.mentioned_group_ids,
        "groupMentions": msg.group_mentions,
        "replyToMessageId": msg.reply_to_message_id,
        "createdAt": msg.created_at,
    })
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

async fn create_group(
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

async fn update_group(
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

fn validate_member_name(raw: &str) -> Result<String, DomainError> {
    if raw.contains('\0') {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Text cannot contain NUL characters",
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
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Member name cannot contain whitespace",
        ));
    }
    Ok(trimmed.to_string())
}

pub(super) fn normalize_session_name(raw: &str, max_length: usize) -> Result<String, DomainError> {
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

pub(super) fn json_error_response(status: StatusCode, body: Value, rid: &str) -> Response {
    let mut resp = (status, Json(body)).into_response();
    if let Ok(val) = HeaderValue::from_str(rid) {
        resp.headers_mut().insert("x-request-id", val);
    }
    resp
}

pub(super) async fn build_member_metadata(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<Value, DomainError> {
    let mut room = state.storage.get_room(room_id).await?;
    state.attach_room_repository_key_async(&mut room).await;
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
    let sessions = state
        .storage
        .list_channel_sessions(room_id, channel_id)
        .await?;
    let mut room_channels = state.storage.list_channels(room_id, Some("active")).await?;
    room_channels.sort_by(|a, b| {
        (!a.is_default)
            .cmp(&(!b.is_default))
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut joined_by_session: HashMap<String, Vec<Value>> = HashMap::new();
    for channel in &room_channels {
        let ch_members = if channel.id == channel_id {
            members
                .iter()
                .filter(|m| m.deleted_at.is_none() && m.kind == MemberKind::Agent)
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

pub(super) fn changed_member_json(
    member: &Member,
    channel_id: Option<&str>,
    metadata: Value,
    session_close: Option<Value>,
) -> Value {
    let mut val = serde_json::to_value(member).unwrap_or_else(|_| json!({}));
    if let Some(obj) = val.as_object_mut() {
        obj.insert("channelId".into(), json!(channel_id));
        obj.insert("metadata".into(), metadata);
        if let Some(sc) = session_close {
            obj.insert("sessionClose".into(), sc);
        }
    }
    val
}

pub(super) enum SessionRenameErr {
    Unsupported(String),
    NotFound(String),
    Rejected(String),
    Unavailable(String),
}

impl SessionRenameErr {
    pub(super) fn status(&self) -> StatusCode {
        match self {
            Self::Unsupported(_) => StatusCode::BAD_REQUEST,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Rejected(_) => StatusCode::CONFLICT,
            Self::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::Unsupported(_) => "session_rename_unsupported",
            Self::NotFound(_) => "session_not_found",
            Self::Rejected(_) => "session_rename_rejected",
            Self::Unavailable(_) => "codex_daemon_unavailable",
        }
    }

    pub(super) fn direct_message(&self) -> &str {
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

pub(super) struct CodexRenamedSnapshot {
    pub(super) id: String,
    pub(super) provider: Option<String>,
    pub(super) name: String,
    pub(super) status: String,
    pub(super) archived: bool,
    pub(super) model: Option<String>,
    pub(super) reasoning_effort: Option<String>,
    pub(super) cwd: Option<String>,
    pub(super) usable: bool,
}

pub(super) async fn rename_codex_session_rpc(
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

    pub(super) fn message(&self) -> &str {
        match self {
            Self::Rejected { message, .. } | Self::Unknown { message, .. } => message,
        }
    }

    pub(super) fn status_label(&self) -> &'static str {
        if self.is_unknown() {
            "unknown"
        } else {
            "rejected"
        }
    }
}

pub(super) fn is_session_not_found_error(err: &DomainError) -> bool {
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

async fn close_session_locked(
    state: &AppState,
    session_id: &str,
) -> Result<&'static str, SessionCloseErr> {
    remember_runtime_from_storage(state, session_id).await;
    match state.runtime_adapter.close_session(session_id).await {
        Ok(_) => Ok("closed"),
        Err(err) => {
            if is_session_not_found_error(&err) {
                Ok("not_found")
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

async fn close_session_if_unreferenced(
    state: &AppState,
    session_id: &str,
) -> Result<Option<&'static str>, SessionCloseErr> {
    let _guard = state.session_guard.lock(session_id).await;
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
    close_session_locked(state, session_id).await.map(Some)
}

async fn delete_group(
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

async fn create_member(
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

async fn remove_member(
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

pub(super) fn parse_strict_runtime(raw: &str) -> Result<AgentRuntime, DomainError> {
    AgentRuntime::parse(raw.trim()).ok_or_else(|| {
        DomainError::invalid_input("validation_error", format!("Unsupported runtime: {raw}"))
    })
}

pub(super) fn session_activity_for(runtime: &str, presence: Presence) -> String {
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

pub(super) fn external_session_activity_for(runtime: &str) -> String {
    match runtime.trim().to_ascii_lowercase().as_str() {
        "antigravity" => "外部 Antigravity 会话（收件箱待拉取）".into(),
        "grok" => "外部 Grok Build 会话（收件箱待拉取）".into(),
        "claude" => "外部 Claude Code 会话（收件箱待拉取）".into(),
        _ => "外部 Codex 会话（收件箱待拉取）".into(),
    }
}

fn validate_hosting_mode_transition(
    member: &Member,
    next_mode: HostingMode,
) -> Result<(), DomainError> {
    if member.kind == MemberKind::Human {
        return Err(DomainError::invalid_input(
            "human_member_hosting_mode_forbidden",
            "固定用户成员不支持设置外部会话模式",
        ));
    }
    if next_mode == HostingMode::External {
        if member.session_id.is_none() {
            return Err(DomainError::invalid_input(
                "member_not_bound",
                "未绑定会话的成员不能设为外部会话模式",
            ));
        }
        if member.hosting_mode == HostingMode::Managed && member.presence == Presence::Busy {
            return Err(DomainError::conflict(
                "member_busy",
                "该成员正在忙碌，请先打断再切换为外部会话模式",
            ));
        }
    }
    Ok(())
}

async fn resolve_member_runtime(state: &AppState, room_id: &str, member: &Member) -> String {
    if let Some(ref sid) = member.session_id {
        if let Ok(Some(sess)) = state.storage.find_session(room_id, sid).await {
            let trimmed = sess.runtime.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    let src = member.activity_source.trim();
    if matches!(src, "codex" | "antigravity" | "grok" | "claude") {
        src.to_string()
    } else {
        "codex".to_string()
    }
}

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
        presence: Presence::Available,
        observed_at: Some(now),
    })
}

pub(super) fn presence_from_session_status(status: &str, archived: bool) -> Presence {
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

    Ok(Session {
        id: sid.to_string(),
        name: item_name,
        provider: item_provider,
        can_rename: item_rt == "codex",
        runtime: item_rt,
        model: item_model,
        presence: presence_from_session_status(status, archived),
        observed_at: Some(now),
    })
}

async fn add_member(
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

async fn member_catalog(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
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
            DomainError::not_found("member_not_found", "聊天室成员不存在"),
            rid,
        )
    })?;
    let catalog_members: Vec<Value> = members
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "kind": m.kind,
                "name": m.name,
                "groupId": m.group_id,
            })
        })
        .collect();
    let working_path = if ch.working_path.is_empty() {
        room.workspace_path.clone()
    } else {
        ch.working_path
    };
    Ok(Json(json!({
        "channelId": ch.id,
        "workingPath": working_path,
        "roomId": room.id,
        "roomName": room.name,
        "roomDescription": room.description,
        "workspacePath": room.workspace_path,
        "memberId": target.id,
        "members": catalog_members,
    }))
    .into_response())
}

async fn member_context(
    State(state): State<AppState>,
    Path((channel_id, member_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<ContextBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let image_mode =
        ImagePathMode::from_headers(&headers).map_err(|e| AppError::new(e, rid.clone()))?;

    let message_id = validate_optional_reference_id(body.message_id)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if let Some(seq) = body.message_seq {
        if seq < 1 {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
    }
    let keyword = match body.keyword {
        None => None,
        Some(raw) => {
            if raw.contains('\0') {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Validation error"),
                    rid,
                ));
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 200 {
                return Err(AppError::new(
                    DomainError::invalid_input("validation_error", "Keyword cannot be blank"),
                    rid,
                ));
            }
            Some(trimmed.to_string())
        }
    };
    if let Some(seq) = body.before_seq {
        if seq < 1 {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
    }
    if let Some(seq) = body.after_seq {
        if seq < 0 {
            return Err(AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid,
            ));
        }
    }
    if !(1..=200).contains(&body.limit) {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    if message_id.is_some() && body.message_seq.is_some() {
        return Err(AppError::new(
            DomainError::invalid_input(
                "validation_error",
                "Choose either message_id or message_seq",
            ),
            rid,
        ));
    }
    if (message_id.is_some() || body.message_seq.is_some())
        && (keyword.is_some() || body.before_seq.is_some() || body.after_seq.is_some())
    {
        return Err(AppError::new(
            DomainError::invalid_input(
                "validation_error",
                "Single message lookup cannot include filters or cursors",
            ),
            rid,
        ));
    }
    if body.before_seq.is_some() && body.after_seq.is_some() {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Choose one pagination direction"),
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
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let active = state
        .storage
        .find_member(&ch.room_id, &ch.id, &member_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    if active.is_none() {
        return Err(AppError::new(
            DomainError::not_found("member_not_found", "聊天室成员不存在"),
            rid,
        ));
    }

    let forward = body.after_seq.is_some();
    let (mut messages, more, resolved_message_id) = if let Some(ref mid) = message_id {
        let found = state
            .storage
            .find_message(&ch.room_id, &ch.id, mid)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
            .filter(|m| {
                m.sender_id == member_id || m.recipient_ids.iter().any(|r| r == &member_id)
            });
        let Some(msg) = found else {
            return Err(AppError::new(
                DomainError::not_found("message_not_visible", "消息不存在或不在查阅范围内"),
                rid,
            ));
        };
        let resolved_id = msg.id.clone();
        (vec![msg], false, Some(resolved_id))
    } else if let Some(seq) = body.message_seq {
        let found = state
            .storage
            .find_message_by_seq(&ch.room_id, &ch.id, seq)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?
            .filter(|m| {
                m.sender_id == member_id || m.recipient_ids.iter().any(|r| r == &member_id)
            });
        let Some(msg) = found else {
            return Err(AppError::new(
                DomainError::not_found("message_not_visible", "消息不存在或不在查阅范围内"),
                rid,
            ));
        };
        let resolved_id = msg.id.clone();
        (vec![msg], false, Some(resolved_id))
    } else {
        let page = state
            .storage
            .select_message_window_page(
                &ch.room_id,
                &ch.id,
                &MessageFilter {
                    member_id: Some(member_id.clone()),
                    keyword: keyword.clone(),
                    before_seq: body.before_seq,
                    after_seq: body.after_seq,
                    limit: body.limit,
                    ..Default::default()
                },
                forward,
            )
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        let more = if forward {
            page.has_newer
        } else {
            page.has_more
        };
        (page.messages, more, None)
    };

    let query_id = if !messages.is_empty() {
        let qid = new_tsid();
        let msg_ids: Vec<String> = messages.iter().map(|m| m.id.clone()).collect();
        state
            .storage
            .record_context_query(&MemberContextQuery {
                id: qid.clone(),
                room_id: ch.room_id.clone(),
                channel_id: ch.id.clone(),
                member_id: member_id.clone(),
                message_id: resolved_message_id,
                keyword,
                before_seq: body.before_seq,
                after_seq: body.after_seq,
                page_limit: body.limit,
                provided_at: Utc::now(),
                message_ids: msg_ids,
            })
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        Some(qid)
    } else {
        None
    };

    project_messages_images(&state, &ch.room_id, &ch.id, &mut messages, image_mode).await;

    let next_before_seq = if more && !forward {
        messages.first().map(|m| m.seq)
    } else {
        None
    };
    let next_after_seq = if more && forward {
        messages.last().map(|m| m.seq)
    } else {
        None
    };
    let context_messages: Vec<Value> = messages.iter().map(context_message_json).collect();

    Ok(Json(json!({
        "queryId": query_id,
        "messages": context_messages,
        "hasMore": more,
        "nextBeforeSeq": next_before_seq,
        "nextAfterSeq": next_after_seq,
    }))
    .into_response())
}

pub mod sessions;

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
            "/channel/{channel_id}/member/{member_id}/catalog",
            get(member_catalog),
        )
        .route(
            "/channel/{channel_id}/member/{member_id}/context",
            post(member_context),
        )
        .merge(sessions::router())
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::sessions::*;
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
        sessions: Mutex<Vec<Value>>,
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
            _runtime: &'a str,
            _cwd: &'a str,
        ) -> BoxFuture<'a, Result<Value, DomainError>> {
            let items = self.sessions.lock().unwrap().clone();
            Box::pin(async move { Ok(Value::Array(items)) })
        }

        fn find_session<'a>(
            &'a self,
            session_id: &'a str,
            _runtime: Option<&'a str>,
        ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
            let items = self.sessions.lock().unwrap().clone();
            let sid = session_id.to_string();
            Box::pin(async move {
                Ok(items.into_iter().find(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| id.eq_ignore_ascii_case(&sid))
                }))
            })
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
        let (dir, storage, adapter, app) = setup_app().await;
        let ws = dir.path().to_string_lossy().to_string();
        let now = Utc::now();
        let sess_agy = "11111111-1111-4111-8111-111111111111";
        let sess_keep = "22222222-2222-4222-8222-222222222222";
        adapter.sessions.lock().unwrap().extend([
            json!({
                "id": sess_agy,
                "provider": "antigravity",
                "runtime": "antigravity",
                "name": "agy-1",
                "status": "idle",
                "archived": false,
                "cwd": ws,
            }),
            json!({
                "id": sess_keep,
                "provider": "antigravity",
                "runtime": "antigravity",
                "name": "keep-1",
                "status": "idle",
                "archived": false,
                "cwd": ws,
            }),
        ]);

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
                    id: sess_agy.into(),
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
            Some(json!({ "sessionId": sess_agy, "runtime": "antigravity" })),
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
        assert_eq!(migrated["sessionId"], sess_agy);
        assert!(adapter.closed_sessions.lock().unwrap().is_empty());
        let migrated_id = migrated["id"].as_str().unwrap().to_string();

        // Also bind sess_agy in c1 inside g1 so we can test shared session protection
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
            Some(json!({ "sessionId": sess_agy, "runtime": "antigravity" })),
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
        // sess_agy is STILL bound in c2 -> must NOT close session!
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
            Some(json!({ "sessionId": sess_keep, "runtime": "antigravity" })),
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

        // Now POST /remove on the last binding in c2 with default closeSession=true -> MUST close sess_agy!
        let (st, removed_resp) = json_req(
            &app,
            "POST",
            &format!("/api/channel/c2/member/{migrated_id}/remove"),
            Some(json!({})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(removed_resp["sessionClose"]["sessionId"], sess_agy);
        assert_eq!(removed_resp["sessionClose"]["status"], "closed");
        assert_eq!(*adapter.closed_sessions.lock().unwrap(), vec![sess_agy]);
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

            fn find_session<'a>(
                &'a self,
                session_id: &'a str,
                _runtime: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
                let list = self.sessions.lock().unwrap().clone();
                let sid = session_id.to_string();
                Box::pin(async move {
                    Ok(list.into_iter().find(|item| {
                        item.get("id")
                            .and_then(Value::as_str)
                            .is_some_and(|id| id.eq_ignore_ascii_case(&sid))
                    }))
                })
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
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

        // 3. POST /bind rejects human member (409) and archived channel (409)
        let (st, err) = json_req(
            &app,
            "POST",
            "/api/channel/c1/member/u1/bind",
            Some(json!({ "sessionId": "11111111-1111-4111-8111-111111111111" })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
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
                                            hosting_mode:
                                                conflua_domain::models::HostingMode::Managed,
                                            last_external_seen_at: None,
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
                        hosting_mode: conflua_domain::models::HostingMode::Managed,
                        last_external_seen_at: None,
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
                Some(
                    json!({ "sessionId": "11111111-1111-4111-8111-111111111111", "model": "gpt-5.4" }),
                ),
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
                Some(json!({ "sessionId": "11111111-1111-4111-8111-111111111111", "model": "gpt-5.4" })),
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

            fn find_session<'a>(
                &'a self,
                session_id: &'a str,
                _runtime: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
                let items = self.sessions.lock().unwrap().clone();
                let sid = session_id.to_string();
                Box::pin(async move {
                    Ok(items.into_iter().find(|item| {
                        item.get("id")
                            .and_then(Value::as_str)
                            .is_some_and(|id| id.eq_ignore_ascii_case(&sid))
                    }))
                })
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

        // 3. DB-only session absent from runtime MUST NOT silently fall back -> 503 session_metadata_unavailable.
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
            StatusCode::SERVICE_UNAVAILABLE,
            "unexpected response: {added_stored}"
        );
        assert_eq!(added_stored["code"], "session_metadata_unavailable");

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

    #[tokio::test]
    async fn wave2_members_groups_catalog_context_and_bind_contracts() {
        use conflua_domain::models::{Channel, ChannelStatus, Message, Room, WorkspaceKind};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};

        #[derive(Default)]
        struct InspectMockAdapter {
            sessions: Mutex<HashMap<String, Result<Option<Value>, DomainError>>>,
            create_without_id: Mutex<bool>,
        }

        impl RuntimeAdapterPort for InspectMockAdapter {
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

            fn find_session<'a>(
                &'a self,
                session_id: &'a str,
                _runtime: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Option<Value>, DomainError>> {
                let outcome = self
                    .sessions
                    .lock()
                    .unwrap()
                    .get(session_id)
                    .cloned()
                    .unwrap_or(Ok(None));
                Box::pin(async move { outcome })
            }

            fn create_session<'a>(
                &'a self,
                _runtime: &'a str,
                _cwd: &'a str,
                _model: Option<&'a str>,
                _effort: Option<&'a str>,
            ) -> BoxFuture<'a, Result<Value, DomainError>> {
                let omit_id = *self.create_without_id.lock().unwrap();
                Box::pin(async move {
                    if omit_id {
                        Ok(json!({ "status": "idle" }))
                    } else {
                        Ok(json!({
                            "id": "99999999-9999-4999-8999-999999999999",
                            "runtime": "codex",
                            "provider": "openai",
                            "name": "Created",
                            "status": "idle",
                        }))
                    }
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

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("wave2_members.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();
        let ws = dir.path().join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        let ws_str = ws.to_string_lossy().to_string();

        let room_id = "0SF3S536W02SH";
        let c1_id = "0SF3S536W02S1";
        let c2_id = "0SF3S536W02S2";
        let c_arch_id = "0SF3S536W02S3";

        storage
            .insert_room(&Room {
                id: room_id.into(),
                name: "Wave2Room".into(),
                workspace_path: ws_str.clone(),
                raw_workspace_path: ws_str.clone(),
                description: "room desc".into(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        for (cid, name, is_def, status) in [
            (c1_id, "default", true, ChannelStatus::Active),
            (c2_id, "dev", false, ChannelStatus::Active),
            (c_arch_id, "arch", false, ChannelStatus::Archived),
        ] {
            storage
                .insert_channel(&Channel {
                    id: cid.into(),
                    room_id: room_id.into(),
                    name: name.into(),
                    description: String::new(),
                    working_path: ws_str.clone(),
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
                room_id,
                c1_id,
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
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let sid_valid = "11111111-1111-4111-8111-111111111111";
        let sid_archived = "22222222-2222-4222-8222-222222222222";
        let sid_error = "33333333-3333-4333-8333-333333333333";
        let sid_unconn = "44444444-4444-4444-8444-444444444444";
        let sid_no_cwd = "55555555-5555-4555-8555-555555555555";
        let sid_wrong_id = "66666666-6666-4666-8666-666666666666";
        let sid_down = "77777777-7777-4777-8777-777777777777";
        let sid_c2_only = "88888888-8888-4888-8888-888888888888";

        let adapter = Arc::new(InspectMockAdapter::default());
        {
            let mut map = adapter.sessions.lock().unwrap();
            map.insert(
                sid_valid.into(),
                Ok(Some(json!({
                    "id": sid_valid,
                    "provider": "openai",
                    "runtime": "codex",
                    "name": "Valid",
                    "status": "idle",
                    "archived": false,
                    "model": "gpt-5.4",
                    "cwd": ws_str,
                }))),
            );
            map.insert(
                sid_archived.into(),
                Ok(Some(json!({
                    "id": sid_archived,
                    "runtime": "codex",
                    "status": "idle",
                    "archived": true,
                    "cwd": ws_str,
                }))),
            );
            map.insert(
                sid_error.into(),
                Ok(Some(json!({
                    "id": sid_error,
                    "runtime": "codex",
                    "status": "error",
                    "archived": false,
                    "cwd": ws_str,
                }))),
            );
            map.insert(
                sid_unconn.into(),
                Ok(Some(json!({
                    "id": sid_unconn,
                    "runtime": "codex",
                    "status": "unavailable",
                    "archived": false,
                    "cwd": ws_str,
                }))),
            );
            map.insert(
                sid_no_cwd.into(),
                Ok(Some(json!({
                    "id": sid_no_cwd,
                    "runtime": "codex",
                    "status": "idle",
                    "archived": false,
                }))),
            );
            map.insert(
                sid_wrong_id.into(),
                Ok(Some(json!({
                    "id": sid_valid,
                    "runtime": "codex",
                    "status": "idle",
                    "archived": false,
                    "cwd": ws_str,
                }))),
            );
            map.insert(
                sid_down.into(),
                Err(DomainError::unavailable("codex_daemon_unavailable", "down")),
            );
            map.insert(
                sid_c2_only.into(),
                Ok(Some(json!({
                    "id": sid_c2_only,
                    "runtime": "codex",
                    "status": "idle",
                    "archived": false,
                    "cwd": ws_str,
                }))),
            );
        }

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap()
        .with_runtime_adapter(adapter.clone());
        let app = crate::build_app(state.clone());

        // 1. Group projection (MemberGroupNode), snake_case alias, name: null -> 422, parentGroupId: "" -> 422, DELETE invalid bool -> 422
        let (st, g_z) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/group"),
            Some(json!({ "name": "Zeta" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(g_z.as_object().unwrap().len(), 3);
        assert!(g_z.get("roomId").is_none());
        let gz_id = g_z["id"].as_str().unwrap().to_string();

        let (st, g_a) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/group"),
            Some(json!({ "name": "Alpha", "parent_group_id": gz_id })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(g_a["parentGroupId"], gz_id);
        let ga_id = g_a["id"].as_str().unwrap().to_string();

        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/group"),
            Some(json!({ "name": "BadParent", "parentGroupId": "" })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) = json_req(
            &app,
            "PATCH",
            &format!("/api/channel/{c1_id}/member/group/{ga_id}"),
            Some(json!({ "name": null })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) = json_req(
            &app,
            "DELETE",
            &format!("/api/channel/{c1_id}/member/group/{ga_id}?confirm_contents=notabool"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // 2. GET /member/tree sorted by (name, id) + MemberGroupNode projection
        let (st, m_z) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member"),
            Some(json!({ "name": " \tZed\n", "group_id": ga_id })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(m_z["name"], "Zed");
        assert_eq!(m_z["activitySource"], "unknown");
        assert!(m_z.as_object().unwrap().contains_key("channelId"));
        assert!(m_z["channelId"].is_null());
        let mz_id = m_z["id"].as_str().unwrap().to_string();

        let (st, m_a) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member"),
            Some(json!({ "name": "Amy" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let ma_id = m_a["id"].as_str().unwrap().to_string();

        let (st, tree) = json_req(
            &app,
            "GET",
            &format!("/api/channel/{c1_id}/member/tree"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let g_names: Vec<&str> = tree["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| {
                assert_eq!(g.as_object().unwrap().len(), 3);
                g["name"].as_str().unwrap()
            })
            .collect();
        assert_eq!(g_names, vec!["Alpha", "Zeta"]);
        let m_names: Vec<&str> = tree["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["name"].as_str().unwrap())
            .collect();
        assert_eq!(m_names, vec!["Amy", "Zed", "用户"]);

        // 3. POST /bind & POST /member/add strict inspect & UUID checks + BindMemberBody extra forbid
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{ma_id}/bind"),
            Some(json!({ "sessionId": sid_valid, "provider": "openai" })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{ma_id}/bind"),
            Some(json!({ "sessionId": "not-a-uuid" })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "session_id_invalid");

        for (bad_sid, expected_st, expected_code) in [
            (sid_archived, StatusCode::CONFLICT, "session_archived"),
            (sid_error, StatusCode::CONFLICT, "session_error"),
            (sid_unconn, StatusCode::CONFLICT, "session_not_connected"),
            (
                sid_no_cwd,
                StatusCode::CONFLICT,
                "session_directory_mismatch",
            ),
            (
                sid_wrong_id,
                StatusCode::CONFLICT,
                "session_identity_mismatch",
            ),
            (
                sid_down,
                StatusCode::SERVICE_UNAVAILABLE,
                "session_metadata_unavailable",
            ),
            (
                "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                StatusCode::SERVICE_UNAVAILABLE,
                "session_metadata_unavailable",
            ),
        ] {
            let (st, err) = json_req(
                &app,
                "POST",
                &format!("/api/channel/{c1_id}/member/{ma_id}/bind"),
                Some(json!({ "session_id": bad_sid })),
            )
            .await;
            assert_eq!(st, expected_st, "sid={bad_sid} err={err}");
            assert_eq!(err["code"], expected_code, "sid={bad_sid} err={err}");
        }

        // Bind valid session to Amy in c1 and also add it in c2 & c_arch to verify metadata scoping & cross-channel session events
        let (st, bound_amy) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{ma_id}/bind"),
            Some(json!({ "session_id": sid_valid })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert!(bound_amy.as_object().unwrap().contains_key("channelId"));
        assert!(bound_amy["channelId"].is_null());

        // Add sid_c2_only in c2 so we verify c1 metadata does NOT include c2-only session
        let (st, _) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c2_id}/member/add"),
            Some(json!({
                "name": "C2Only",
                "session": { "kind": "existing", "id": sid_c2_only, "runtime": "codex" }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);

        // Also seed an archived-channel binding to sid_valid; metadata joinedChannels MUST exclude c_arch
        storage
            .insert_member(
                room_id,
                c_arch_id,
                &Member {
                    id: "m-arch-1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some(sid_valid.into()),
                    group_id: None,
                    name: "ArchPeer".into(),
                    initials: "AP".into(),
                    presence: Presence::Offline,
                    activity: "offline".into(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let c1_events_before = storage
            .list_room_events_after(room_id, c1_id, 0, 100)
            .await
            .unwrap()
            .len();
        let (st, c2_shared) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c2_id}/member/add"),
            Some(json!({
                "name": "C2Shared",
                "session": { "kind": "existing", "id": sid_valid, "runtime": "codex" }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        // Cross-channel 'session' event must have been appended to c1!
        let c1_events_after = storage
            .list_room_events_after(room_id, c1_id, 0, 100)
            .await
            .unwrap();
        assert!(c1_events_after.len() > c1_events_before);
        assert!(c1_events_after
            .iter()
            .skip(c1_events_before)
            .any(|ev| ev.kind == "session" && ev.entity_id == sid_valid));

        // Verify c2_shared.metadata.sessions excludes c_arch from joinedChannels!
        let c2_sessions = c2_shared["metadata"]["sessions"].as_array().unwrap();
        let shared_sess_meta = c2_sessions.iter().find(|s| s["id"] == sid_valid).unwrap();
        let joined_ids: Vec<&str> = shared_sess_meta["joinedChannels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].as_str().unwrap())
            .collect();
        assert_eq!(joined_ids, vec![c1_id, c2_id]);

        // 4. POST /member/add(new) without returned id -> 503 session_create_unknown with outcome/sessionId/recovery
        *adapter.create_without_id.lock().unwrap() = true;
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/add"),
            Some(json!({
                "name": "NoIdBot",
                "session": { "kind": "new", "model": "gpt-5.4" }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(err["code"], "session_create_unknown");
        assert_eq!(err["outcome"], "unknown");
        assert!(err.as_object().unwrap().contains_key("sessionId"));
        assert!(err["sessionId"].is_null());
        assert_eq!(err["recovery"], "list_sessions");

        // 5. POST /member/{id}/remove with closeSession: false MUST serialize "sessionClose": null and "channelId": null
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{mz_id}/remove"),
            Some(json!({ "closeSession": false, "expectedSessionId": "bad-uuid" })),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "session_id_invalid");

        let (st, rem_unbound) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{mz_id}/remove"),
            Some(json!({ "close_session": false })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(rem_unbound
            .as_object()
            .unwrap()
            .contains_key("sessionClose"));
        assert!(rem_unbound["sessionClose"].is_null());
        assert!(rem_unbound.as_object().unwrap().contains_key("channelId"));
        assert!(rem_unbound["channelId"].is_null());

        // Also check c1 metadata now only includes sid_valid (NOT sid_c2_only!)
        let c1_sess_ids: Vec<&str> = rem_unbound["metadata"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect();
        assert_eq!(c1_sess_ids, vec![sid_valid]);

        // 6. GET /member/{id}/catalog exact schema + X-Conflua-Session-Id caller check
        let req_bad_caller = Request::builder()
            .method("GET")
            .uri(format!("/api/channel/{c1_id}/member/{ma_id}/catalog"))
            .header("x-conflua-session-id", sid_c2_only)
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req_bad_caller).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let err: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(err["code"], "session_not_joined");

        let req_ok_caller = Request::builder()
            .method("GET")
            .uri(format!("/api/channel/{c1_id}/member/{ma_id}/catalog"))
            .header("x-conflua-session-id", sid_valid)
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req_ok_caller).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let cat: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(cat["channelId"], c1_id);
        assert_eq!(cat["workingPath"], ws_str);
        assert_eq!(cat["roomId"], room_id);
        assert_eq!(cat["roomName"], "Wave2Room");
        assert_eq!(cat["roomDescription"], "room desc");
        assert_eq!(cat["workspacePath"], ws_str);
        assert_eq!(cat["memberId"], ma_id);
        assert!(cat.get("channelName").is_none());
        assert!(cat.get("memberName").is_none());
        for m in cat["members"].as_array().unwrap() {
            assert_eq!(m.as_object().unwrap().len(), 4);
            assert!(m.get("sessionId").is_none());
        }

        // 7. POST /member/{id}/context: visibility, forward pagination, ContextMessage projection,
        //    validation, archived guard, image projection, and conditional audit queryId
        let (st, m_other) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member"),
            Some(json!({ "name": "OtherBot" })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let other_id = m_other["id"].as_str().unwrap().to_string();

        // Store a valid 1x1 PNG to test X-Conflua-Image-Paths: local
        let png_1x1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0xDA, 0x63, 0xFC, 0xCF, 0xC0, 0x50, 0x0F, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xA9,
            0x8C, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let img = state
            .images
            .for_channel(c1_id)
            .unwrap()
            .save(room_id, png_1x1)
            .unwrap();
        let img_url = format!("/api/channel/{c1_id}/image/{}", img.id);

        for (seq, id, sender_id, recipient_id, content) in [
            (
                1,
                "msg-1",
                "u1",
                ma_id.as_str(),
                format!("hi ![p]({img_url})"),
            ),
            (
                2,
                "msg-2",
                "u1",
                other_id.as_str(),
                "secret for other".to_string(),
            ),
            (3, "msg-3", ma_id.as_str(), "u1", "reply 3".to_string()),
            (4, "msg-4", "u1", ma_id.as_str(), "followup 4".to_string()),
        ] {
            storage
                .insert_message(
                    room_id,
                    c1_id,
                    &Message {
                        id: id.into(),
                        publication_id: Some(format!("pub-{seq}")),
                        seq,
                        sender_id: sender_id.into(),
                        sender_name: "Sender".into(),
                        content,
                        capabilities: vec![],
                        mentioned_member_ids: vec![recipient_id.into()],
                        mentioned_group_ids: vec![],
                        group_mentions: vec![],
                        recipient_ids: vec![recipient_id.into()],
                        reply_to_message_id: None,
                        created_at: now,
                        deliveries: vec![],
                    },
                )
                .await
                .unwrap();
        }

        // Single-message query to invisible message -> 404 message_not_visible (no privilege escalation!)
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{ma_id}/context"),
            Some(json!({ "messageSeq": 2 })),
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["code"], "message_not_visible");

        // Mutual exclusivity & bounds -> 422 validation_error
        for bad_body in [
            json!({ "messageId": "msg-1", "messageSeq": 1 }),
            json!({ "messageId": "msg-1", "keyword": "hi" }),
            json!({ "beforeSeq": 4, "afterSeq": 0 }),
            json!({ "limit": 0 }),
            json!({ "limit": 201 }),
            json!({ "keyword": "   " }),
        ] {
            let (st, err) = json_req(
                &app,
                "POST",
                &format!("/api/channel/{c1_id}/member/{ma_id}/context"),
                Some(bad_body),
            )
            .await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(err["code"], "validation_error");
        }

        // Archived channel -> 409 channel_archived
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c_arch_id}/member/m-arch-1/context"),
            Some(json!({ "limit": 10 })),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "channel_archived");

        // Missing member -> 404 member_not_found
        let (st, err) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/no-such-member/context"),
            Some(json!({ "limit": 10 })),
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["code"], "member_not_found");

        // Forward pagination (afterSeq=0, limit=2) returns earliest 2 visible messages [seq 1, seq 3] + nextAfterSeq=3 + local image path
        let req_ctx = Request::builder()
            .method("POST")
            .uri(format!("/api/channel/{c1_id}/member/{ma_id}/context"))
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-conflua-session-id", sid_valid)
            .header("x-conflua-image-paths", "local")
            .body(Body::from(
                json!({ "after_seq": 0, "limit": 2 }).to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req_ctx).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let ctx: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(ctx["queryId"].as_str().is_some());
        assert_eq!(ctx["hasMore"], true);
        assert!(ctx["nextBeforeSeq"].is_null());
        assert_eq!(ctx["nextAfterSeq"], 3);
        assert!(ctx.get("memberId").is_none());
        let msgs = ctx["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["seq"], 1);
        assert_eq!(msgs[1]["seq"], 3);
        assert!(msgs[0]["content"]
            .as_str()
            .unwrap()
            .contains(&img.path.replace('\\', "/")));
        // ContextMessage projection must omit publicationId, recipientIds, deliveries
        assert!(msgs[0].get("publicationId").is_none());
        assert!(msgs[0].get("recipientIds").is_none());
        assert!(msgs[0].get("deliveries").is_none());

        // Empty result -> queryId is null, hasMore is false
        let (st, empty_ctx) = json_req(
            &app,
            "POST",
            &format!("/api/channel/{c1_id}/member/{ma_id}/context"),
            Some(json!({ "keyword": "nonexistent-needle" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(empty_ctx["queryId"].is_null());
        assert_eq!(empty_ctx["hasMore"], false);
        assert_eq!(empty_ctx["messages"].as_array().unwrap().len(), 0);
    }
}
