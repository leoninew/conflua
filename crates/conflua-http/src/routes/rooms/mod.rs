mod channels;
mod crud;
mod events_ws;
#[cfg(test)]
mod tests;

use axum::routing::{get, patch, post};
use axum::Router;
use conflua_domain::domain_error::{DomainError, DomainErrorKind};
use conflua_domain::models::{Channel, Member, MemberKind, Presence};
use conflua_domain::tsid::new_tsid;
use conflua_workspace::WorktreeRemovalState;
use futures_util::stream::{self, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::deserialize_some;
use crate::state::AppState;

use channels::{
    archive_channel, channel_clear, channel_worktree_preview, create_channel, delete_channel,
    get_channel, issue_channel_id, list_channels, unarchive_channel, update_channel,
};
use crud::{create_room, delete_room, list_rooms, room_worktree_context, update_room};
use events_ws::{
    channel_activity, channel_event_stream, channel_events, channel_message_heads,
    channel_metadata, channel_skills, channel_snapshot, update_read_cursors,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CreateRoomBody {
    name: String,
    #[serde(alias = "workspace_path")]
    workspace_path: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct UpdateRoomBody {
    name: String,
    #[serde(default, alias = "workspace_path")]
    workspace_path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct DeleteCloseQuery {
    #[serde(default = "default_true", alias = "closeSession")]
    close_session: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct DeleteChannelQuery {
    #[serde(default = "default_true", alias = "closeSession")]
    close_session: bool,
    #[serde(default, alias = "removeWorktree")]
    remove_worktree: bool,
    #[serde(default, alias = "deleteBranch")]
    delete_branch: bool,
    #[serde(default, alias = "forceDeleteBranch")]
    force_delete_branch: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub(super) struct ListChannelsQuery {
    #[serde(default = "default_active")]
    status: String,
    keyword: Option<String>,
    limit: Option<i64>,
    #[serde(default)]
    offset: i64,
}

fn default_active() -> String {
    "active".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CreateChannelBody {
    #[serde(default, alias = "channel_id")]
    channel_id: Option<String>,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default, alias = "use_worktree")]
    use_worktree: bool,
    #[serde(default, alias = "worktree_name")]
    worktree_name: Option<String>,
    #[serde(default, alias = "base_branch")]
    base_branch: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct UpdateChannelBody {
    name: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ArchiveChannelBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
    #[serde(default = "default_true", alias = "close_session")]
    close_session: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct UnarchiveBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    name: Option<Option<String>>,
}

pub(super) struct SessionCloseFailureInfo {
    session_id: String,
    code: String,
    is_unknown: bool,
}

pub(super) fn serialize_session_close_failures(failures: &[SessionCloseFailureInfo]) -> Value {
    let items: Vec<Value> = failures
        .iter()
        .map(|f| {
            json!({
                "sessionId": f.session_id,
                "code": f.code,
                "status": if f.is_unknown { "unknown" } else { "rejected" },
                "bindings": [],
            })
        })
        .collect();
    Value::Array(items)
}

pub(super) fn validate_channel_name_value(raw: &str) -> Result<String, DomainError> {
    if raw.contains('\0') || raw.chars().count() > 40 {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    Ok(trimmed.to_string())
}

pub(super) fn validate_optional_channel_name_patch(
    raw: Option<Option<String>>,
) -> Result<Option<String>, DomainError> {
    match raw {
        None => Ok(None),
        Some(None) => Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        )),
        Some(Some(value)) => validate_channel_name_value(&value).map(Some),
    }
}

pub(super) async fn fill_channel_working_path(state: &AppState, ch: &mut Channel) {
    if ch.working_path.is_empty() {
        if let Ok(room) = state.storage.get_room(&ch.room_id).await {
            ch.working_path = room.workspace_path;
        }
    }
}

const CLOSE_UNREFERENCED_CONCURRENCY: usize = 8;

enum CloseUnreferencedOutcome {
    Skipped,
    Closed(String),
    Failed(SessionCloseFailureInfo),
}

pub(super) async fn close_unreferenced_sessions(
    state: &AppState,
    session_ids: &[String],
) -> (Vec<String>, Vec<SessionCloseFailureInfo>) {
    let mut outcomes: Vec<(usize, CloseUnreferencedOutcome)> =
        stream::iter(session_ids.iter().cloned().enumerate())
            .map(|(idx, sid)| async move {
                match state.storage.has_active_session_bindings(&sid).await {
                    Ok(true) => return (idx, CloseUnreferencedOutcome::Skipped),
                    Ok(false) => {}
                    Err(err) => {
                        return (
                            idx,
                            CloseUnreferencedOutcome::Failed(SessionCloseFailureInfo {
                                session_id: sid,
                                code: err.code,
                                is_unknown: true,
                            }),
                        );
                    }
                }
                if let Ok(Some(runtime)) = state.storage.find_session_runtime(&sid).await {
                    let trimmed = runtime.trim();
                    if !trimmed.is_empty() {
                        state
                            .runtime_adapter
                            .remember_session_runtime(&sid, trimmed);
                    }
                }
                let outcome = match state.runtime_adapter.close_session_on_removal(&sid).await {
                    Ok(_) => CloseUnreferencedOutcome::Closed(sid),
                    Err(err)
                        if err.code == "session_not_found"
                            || err.kind == DomainErrorKind::NotFound =>
                    {
                        CloseUnreferencedOutcome::Closed(sid)
                    }
                    Err(err) => {
                        let is_unknown = matches!(
                            err.kind,
                            DomainErrorKind::Unavailable | DomainErrorKind::Internal
                        ) || err.code == "session_close_unknown";
                        CloseUnreferencedOutcome::Failed(SessionCloseFailureInfo {
                            session_id: sid,
                            code: err.code,
                            is_unknown,
                        })
                    }
                };
                (idx, outcome)
            })
            .buffer_unordered(CLOSE_UNREFERENCED_CONCURRENCY)
            .collect()
            .await;
    outcomes.sort_by_key(|(idx, _)| *idx);

    let mut closed = Vec::new();
    let mut failures = Vec::new();
    for (_, outcome) in outcomes {
        match outcome {
            CloseUnreferencedOutcome::Skipped => {}
            CloseUnreferencedOutcome::Closed(sid) => closed.push(sid),
            CloseUnreferencedOutcome::Failed(info) => failures.push(info),
        }
    }
    (closed, failures)
}

pub(super) fn validate_worktree_removal_preview(
    preview: &WorktreeRemovalState,
    branch_name: Option<&str>,
    delete_branch: bool,
    force_delete_branch: bool,
) -> Result<(), DomainError> {
    if !preview.can_remove_worktree {
        return Err(match preview.worktree_block_reason.as_deref() {
            Some("worktree_dirty") => DomainError::conflict(
                "worktree_dirty",
                "Worktree 存在未提交或未跟踪改动，已拦截删除",
            ),
            Some("worktree_identity_mismatch") => DomainError::conflict(
                "worktree_identity_mismatch",
                "Worktree 身份不匹配，已拦截删除",
            ),
            Some("worktree_git_unavailable") => {
                DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
            }
            _ => DomainError::invalid_input("worktree_git_failed", "Git 操作失败，请核对仓库状态"),
        });
    }

    if delete_branch && preview.branch_exists {
        if !preview.can_delete_branch {
            return Err(match preview.branch_block_reason.as_deref() {
                Some("worktree_branch_switched") => DomainError::conflict(
                    "worktree_branch_switched",
                    "Worktree 当前已切换到其他分支，已拦截删除频道分支",
                ),
                Some("worktree_branch_in_use") => DomainError::conflict(
                    "worktree_branch_in_use",
                    "频道分支正在其他 worktree 中使用，无法删除",
                ),
                Some("worktree_git_unavailable") => {
                    DomainError::invalid_input("worktree_git_unavailable", "无法完成 Git 操作")
                }
                _ => DomainError::invalid_input(
                    "worktree_git_failed",
                    "Git 操作失败，请核对仓库状态",
                ),
            });
        }
        if preview.requires_force_delete_branch && !force_delete_branch {
            return Err(DomainError::conflict(
                "worktree_branch_unmerged",
                format!(
                    "分支 {} 仍有 {} 个未合并提交，请确认强制删除",
                    branch_name.unwrap_or(""),
                    preview.unmerged_commit_count
                ),
            ));
        }
    }
    Ok(())
}

pub(super) struct SnapshotQuery {
    member_id: Option<String>,
    keyword: Option<String>,
    before_seq: Option<i64>,
    after_seq: Option<i64>,
    around_seq: Option<i64>,
    limit: i64,
}

pub(super) fn parse_snapshot_query(
    raw: &std::collections::HashMap<String, String>,
) -> Result<SnapshotQuery, DomainError> {
    let parse_opt_pos_i64 = |key: &str| -> Result<Option<i64>, DomainError> {
        let Some(val) = raw.get(key) else {
            return Ok(None);
        };
        let n = val
            .trim()
            .parse::<i64>()
            .map_err(|_| DomainError::invalid_input("validation_error", "Validation error"))?;
        if n < 1 {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
        Ok(Some(n))
    };

    let member_id = raw.get("member_id").cloned();
    let keyword = match raw.get("keyword") {
        Some(k) => {
            if k.contains('\0') || k.chars().count() > 200 {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "Validation error",
                ));
            }
            Some(k.clone())
        }
        None => None,
    };
    let before_seq = parse_opt_pos_i64("before_seq")?;
    let after_seq = parse_opt_pos_i64("after_seq")?;
    let around_seq = parse_opt_pos_i64("around_seq")?;
    let cursor_count = usize::from(before_seq.is_some())
        + usize::from(after_seq.is_some())
        + usize::from(around_seq.is_some());
    if cursor_count > 1 {
        return Err(DomainError::invalid_input(
            "validation_error",
            "before_seq、after_seq、around_seq 只能指定一个",
        ));
    }
    let limit = match raw.get("limit") {
        Some(v) => {
            let n = v
                .trim()
                .parse::<i64>()
                .map_err(|_| DomainError::invalid_input("validation_error", "Validation error"))?;
            if !(1..=200).contains(&n) {
                return Err(DomainError::invalid_input(
                    "validation_error",
                    "Validation error",
                ));
            }
            n
        }
        None => default_limit_50(),
    };

    Ok(SnapshotQuery {
        member_id,
        keyword,
        before_seq,
        after_seq,
        around_seq,
        limit,
    })
}

fn default_limit_50() -> i64 {
    50
}

#[derive(Debug, Deserialize)]
pub(super) struct EventsQuery {
    #[serde(default)]
    after_event_id: i64,
    #[serde(default = "default_limit_200")]
    limit: i64,
}

fn default_limit_200() -> i64 {
    200
}

pub(super) fn build_fixed_human_member() -> Member {
    Member {
        id: new_tsid(),
        kind: MemberKind::Human,
        session_id: None,
        group_id: None,
        name: "用户".to_string(),
        initials: "用户".to_string(),
        presence: Presence::Available,
        activity: String::new(),
        activity_source: "user".to_string(),
        observed_at: None,
        deleted_at: None,
        hosting_mode: conflua_domain::models::HostingMode::Managed,
        last_external_seen_at: None,
    }
}

pub(super) async fn ensure_human_member(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
) -> Result<(), DomainError> {
    let members = state
        .storage
        .list_members(room_id, channel_id, false)
        .await?;
    if members.iter().any(|m| m.kind == MemberKind::Human) {
        return Ok(());
    }
    let human = build_fixed_human_member();
    state
        .storage
        .insert_member(room_id, channel_id, &human)
        .await
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/room", get(list_rooms).post(create_room))
        .route("/room/{room_id}", patch(update_room).delete(delete_room))
        .route(
            "/room/{room_id}/worktree-context",
            get(room_worktree_context),
        )
        .route(
            "/room/{room_id}/channel",
            get(list_channels).post(create_channel),
        )
        .route("/room/{room_id}/channel/issue-id", post(issue_channel_id))
        .route(
            "/channel/{channel_id}",
            get(get_channel)
                .patch(update_channel)
                .delete(delete_channel),
        )
        .route("/channel/{channel_id}/archive", post(archive_channel))
        .route("/channel/{channel_id}/unarchive", post(unarchive_channel))
        .route(
            "/channel/{channel_id}/worktree-removal-preview",
            get(channel_worktree_preview),
        )
        .route("/channel/{channel_id}/clear", post(channel_clear))
        .route("/channel/{channel_id}/snapshot", get(channel_snapshot))
        .route("/channel/{channel_id}/metadata", get(channel_metadata))
        .route("/channel/{channel_id}/activity", get(channel_activity))
        .route("/channel/{channel_id}/event", get(channel_events))
        .route(
            "/channel/{channel_id}/event/stream",
            get(channel_event_stream),
        )
        .route("/channel/{channel_id}/skills", get(channel_skills))
        .route("/channel/message-heads", get(channel_message_heads))
        .route("/channel/read-cursors", patch(update_read_cursors))
}
