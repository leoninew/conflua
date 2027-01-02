use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::models::{
    validate_reference_id, AgentRuntime, HostingMode, Member, MemberGroup, MemberKind, Message,
    Presence,
};
use conflua_storage::repo::member_ops::normalize_workspace_identity;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::state::AppState;

use super::sessions::remember_runtime_from_storage;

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

pub(super) fn member_group_node_json(group: &MemberGroup) -> Value {
    json!({
        "id": group.id,
        "name": group.name,
        "parentGroupId": group.parent_group_id,
    })
}

pub(super) fn validate_group_name_input(raw: &str) -> Result<String, DomainError> {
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

pub(super) fn validate_optional_reference_id(
    raw: Option<String>,
) -> Result<Option<String>, DomainError> {
    raw.map(|v| validate_reference_id(&v)).transpose()
}

pub(super) fn context_message_json(msg: &Message) -> Value {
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

pub(super) fn validate_member_name(raw: &str) -> Result<String, DomainError> {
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

    pub(super) fn partial_error_message(&self) -> &str {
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

pub(super) async fn rename_codex_session_for_member(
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

pub(super) enum SessionCloseErr {
    Rejected { code: String, message: String },
    Unknown { code: String, message: String },
}

impl SessionCloseErr {
    pub(super) fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown { .. })
    }

    pub(super) fn code(&self) -> &str {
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

pub(super) async fn close_session_locked(
    state: &AppState,
    session_id: &str,
) -> Result<&'static str, SessionCloseErr> {
    remember_runtime_from_storage(state, session_id).await;
    match state
        .runtime_adapter
        .close_session_on_removal(session_id)
        .await
    {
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

pub(super) async fn close_session_if_unreferenced(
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

pub(super) fn validate_hosting_mode_transition(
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

pub(super) async fn resolve_member_runtime(
    state: &AppState,
    room_id: &str,
    member: &Member,
) -> String {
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
