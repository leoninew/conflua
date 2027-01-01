use axum::extract::{Extension, Path, RawQuery, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{
    dedup_preserve_order, normalize_blank_text, validate_reference_id, MemberKind, Task, TaskStatus,
};
use conflua_domain::tsid::new_tsid;
use conflua_storage::repo::tasks::TaskPatch;
use serde::Deserialize;
use serde_json::json;

use crate::error::{
    deserialize_some, get_req_id, validate_cross_project_caller_session, AppError, AppResult,
    JsonBody, RequestId,
};
use crate::state::AppState;

fn validation_error(message: impl Into<String>) -> DomainError {
    DomainError::invalid_input("validation_error", message)
}

fn parse_pos_i64(raw: &str) -> Result<i64, DomainError> {
    let n = raw
        .trim()
        .parse::<i64>()
        .map_err(|_| validation_error("Validation error"))?;
    if n < 1 {
        return Err(validation_error("Validation error"));
    }
    Ok(n)
}

fn parse_bool_query(raw: &str) -> Result<bool, DomainError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(validation_error("Validation error")),
    }
}

fn is_json_content_type(raw: &str) -> bool {
    let media_type = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media_type == "application/json" {
        return true;
    }
    if let Some((type_part, subtype)) = media_type.split_once('/') {
        return !type_part.is_empty()
            && !subtype.contains('/')
            && subtype.ends_with("+json")
            && subtype.len() > "+json".len();
    }
    false
}

struct ParsedListTasksQuery {
    status: Option<TaskStatus>,
    assignee_member_id: Option<String>,
    parent_task_id: Option<String>,
    include_closed: bool,
}

fn parse_list_tasks_query(raw_qs: Option<&str>) -> Result<ParsedListTasksQuery, DomainError> {
    let mut status: Option<TaskStatus> = None;
    let mut assignee_member_id: Option<String> = None;
    let mut parent_task_id: Option<String> = None;
    let mut include_closed = true;

    for (k, v) in url::form_urlencoded::parse(raw_qs.unwrap_or("").as_bytes()) {
        let key = k.as_ref();
        let val = v.into_owned();
        if val.contains('\0') {
            return Err(validation_error("Validation error"));
        }
        match key {
            "status" => {
                let parsed =
                    TaskStatus::parse(&val).ok_or_else(|| validation_error("Validation error"))?;
                status = Some(parsed);
            }
            "assignee_member_id" => {
                assignee_member_id = Some(val);
            }
            "parent_task_id" => {
                parent_task_id = Some(val);
            }
            "include_closed" => {
                include_closed = parse_bool_query(&val)?;
            }
            _ => {}
        }
    }

    Ok(ParsedListTasksQuery {
        status,
        assignee_member_id,
        parent_task_id,
        include_closed,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateTaskBody {
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default, alias = "parent_task_id")]
    parent_task_id: Option<String>,
    #[serde(default, alias = "depends_on_task_ids")]
    depends_on_task_ids: Vec<String>,
    #[serde(default, alias = "assignee_member_id")]
    assignee_member_id: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default, alias = "source_message_seq")]
    source_message_seq: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateTaskBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    title: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    status: Option<Option<String>>,
    #[serde(
        default,
        alias = "parent_task_id",
        deserialize_with = "deserialize_some"
    )]
    parent_task_id: Option<Option<String>>,
    #[serde(
        default,
        alias = "depends_on_task_ids",
        deserialize_with = "deserialize_some"
    )]
    depends_on_task_ids: Option<Option<Vec<String>>>,
    #[serde(
        default,
        alias = "assignee_member_id",
        deserialize_with = "deserialize_some"
    )]
    assignee_member_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    note: Option<Option<String>>,
    #[serde(
        default,
        alias = "source_message_seq",
        deserialize_with = "deserialize_some"
    )]
    source_message_seq: Option<Option<i64>>,
    #[serde(default, alias = "clear_parent")]
    clear_parent: bool,
    #[serde(default, alias = "clear_assignee")]
    clear_assignee: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClearTasksBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    statuses: Option<Option<Vec<String>>>,
}

async fn list_tasks(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    RawQuery(raw_qs): RawQuery,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let query =
        parse_list_tasks_query(raw_qs.as_deref()).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_cross_project_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut tasks = state
        .storage
        .list_tasks(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    if !query.include_closed {
        tasks.retain(|t| !t.status.is_closed());
    }
    if let Some(st) = query.status {
        tasks.retain(|t| t.status == st);
    }
    if let Some(aid) = &query.assignee_member_id {
        tasks.retain(|t| t.assignee_member_id.as_deref() == Some(aid.as_str()));
    }
    if let Some(pid) = &query.parent_task_id {
        tasks.retain(|t| t.parent_task_id.as_deref() == Some(pid.as_str()));
    }
    Ok(Json(json!({ "tasks": tasks })).into_response())
}

async fn get_task(
    State(state): State<AppState>,
    Path((channel_id, task_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_cross_project_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let tasks = state
        .storage
        .list_tasks(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let task = tasks.into_iter().find(|t| t.id == task_id).ok_or_else(|| {
        AppError::new(DomainError::not_found("task_not_found", "任务不存在"), rid)
    })?;
    Ok(Json(task).into_response())
}

async fn get_task_by_seq(
    State(state): State<AppState>,
    Path((channel_id, raw_seq)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let seq = parse_pos_i64(&raw_seq).map_err(|e| AppError::new(e, rid.clone()))?;
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_cross_project_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let tasks = state
        .storage
        .list_tasks(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let task = tasks.into_iter().find(|t| t.seq == seq).ok_or_else(|| {
        AppError::new(DomainError::not_found("task_not_found", "任务不存在"), rid)
    })?;
    Ok(Json(task).into_response())
}

async fn create_task(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateTaskBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let status = match body.status.as_deref() {
        Some(raw) => TaskStatus::parse(raw)
            .ok_or_else(|| AppError::new(validation_error("Validation error"), rid.clone()))?,
        None => TaskStatus::Todo,
    };
    if let Some(ref pid) = body.parent_task_id {
        validate_reference_id(pid).map_err(|e| AppError::new(e, rid.clone()))?;
    }
    if let Some(ref aid) = body.assignee_member_id {
        validate_reference_id(aid).map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let depends_on_task_ids = dedup_preserve_order(body.depends_on_task_ids);
    for dep in &depends_on_task_ids {
        validate_reference_id(dep).map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let description = normalize_blank_text(body.description);
    let note = normalize_blank_text(body.note);

    let now = Utc::now();
    let mut task = Task {
        id: new_tsid(),
        room_id: String::new(),
        channel_id: String::new(),
        seq: 1,
        parent_task_id: body.parent_task_id,
        depends_on_task_ids,
        title: body.title.trim().to_string(),
        description,
        status: TaskStatus::Todo,
        assignee_member_id: body.assignee_member_id,
        created_by_member_id: None,
        note,
        source_message_seq: body.source_message_seq,
        created_at: now,
        updated_at: now,
        started_at: None,
        finished_at: None,
    };
    task.validate_fields()
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let caller_member_id =
        validate_cross_project_caller_session(&state, &headers, &ch.room_id, &ch.id)
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let created_by_member_id = match caller_member_id {
        Some(mid) => Some(mid),
        None => state
            .storage
            .list_members(&ch.room_id, &ch.id, false)
            .await
            .ok()
            .and_then(|members| {
                members
                    .into_iter()
                    .find(|m| m.kind == MemberKind::Human)
                    .map(|m| m.id)
            }),
    };

    task.room_id = ch.room_id;
    task.channel_id = ch.id;
    task.seq = 0;
    task.created_by_member_id = created_by_member_id;
    task.apply_status_timing(status, now);

    let task = state
        .storage
        .create_task_atomic(&mut task)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

async fn update_task(
    State(state): State<AppState>,
    Path((channel_id, task_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateTaskBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if matches!(body.title, Some(None))
        || matches!(body.status, Some(None))
        || matches!(body.depends_on_task_ids, Some(None))
    {
        return Err(AppError::new(validation_error("Validation error"), rid));
    }
    if body.clear_parent && matches!(body.parent_task_id, Some(Some(_))) {
        return Err(AppError::new(
            validation_error("Cannot set and clear the parent together"),
            rid,
        ));
    }
    if body.clear_assignee && matches!(body.assignee_member_id, Some(Some(_))) {
        return Err(AppError::new(
            validation_error("Cannot set and clear the assignee together"),
            rid,
        ));
    }

    // Validate DTO fields up front so invalid input always returns 422 before DB lookups.
    let title = match body.title {
        Some(Some(raw)) => {
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() || trimmed.chars().count() > 200 || trimmed.contains('\0') {
                return Err(AppError::new(validation_error("Validation error"), rid));
            }
            Some(trimmed)
        }
        _ => None,
    };
    let description = match body.description {
        Some(Some(raw)) => {
            if raw.chars().count() > 4000 || raw.contains('\0') {
                return Err(AppError::new(validation_error("Validation error"), rid));
            }
            Some(normalize_blank_text(Some(raw)))
        }
        Some(None) => Some(None),
        None => None,
    };
    let note = match body.note {
        Some(Some(raw)) => {
            if raw.chars().count() > 2000 || raw.contains('\0') {
                return Err(AppError::new(validation_error("Validation error"), rid));
            }
            Some(normalize_blank_text(Some(raw)))
        }
        Some(None) => Some(None),
        None => None,
    };
    let source_message_seq = match body.source_message_seq {
        Some(Some(seq)) if seq < 1 => {
            return Err(AppError::new(validation_error("Validation error"), rid));
        }
        other => other,
    };
    let status = match body.status {
        Some(Some(raw)) => Some(
            TaskStatus::parse(&raw)
                .ok_or_else(|| AppError::new(validation_error("Validation error"), rid.clone()))?,
        ),
        _ => None,
    };
    if let Some(Some(ref pid)) = body.parent_task_id {
        validate_reference_id(pid).map_err(|e| AppError::new(e, rid.clone()))?;
    }
    if let Some(Some(ref aid)) = body.assignee_member_id {
        validate_reference_id(aid).map_err(|e| AppError::new(e, rid.clone()))?;
    }
    let depends_on_task_ids = match body.depends_on_task_ids {
        Some(Some(deps)) => {
            let deduped = dedup_preserve_order(deps);
            for dep in &deduped {
                validate_reference_id(dep).map_err(|e| AppError::new(e, rid.clone()))?;
            }
            Some(deduped)
        }
        _ => None,
    };

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_cross_project_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let patch = TaskPatch {
        title,
        description,
        status,
        parent_task_id: body.parent_task_id,
        clear_parent: body.clear_parent,
        depends_on_task_ids,
        assignee_member_id: body.assignee_member_id,
        clear_assignee: body.clear_assignee,
        note,
        source_message_seq,
    };

    let task = state
        .storage
        .update_task_atomic(&ch.room_id, &ch.id, &task_id, &patch, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(task).into_response())
}

async fn delete_task(
    State(state): State<AppState>,
    Path((channel_id, task_id)): Path<(String, String)>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_cross_project_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    state
        .storage
        .delete_task_atomic(&ch.room_id, &ch.id, &task_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn clear_tasks(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    raw_body: axum::body::Bytes,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let targets: Vec<String> = if raw_body.trim_ascii().is_empty() {
        vec!["done".to_string(), "cancelled".to_string()]
    } else {
        let content_type_ok = headers
            .get(header::CONTENT_TYPE)
            .and_then(|val| val.to_str().ok())
            .is_some_and(is_json_content_type);
        if !content_type_ok {
            return Err(AppError::new(validation_error("Validation error"), rid));
        }
        let parsed: ClearTasksBody = serde_json::from_slice(&raw_body)
            .map_err(|_| AppError::new(validation_error("Validation error"), rid.clone()))?;
        match parsed.statuses {
            None => vec!["done".to_string(), "cancelled".to_string()],
            Some(None) => {
                return Err(AppError::new(validation_error("Validation error"), rid));
            }
            Some(Some(list)) => {
                for raw in &list {
                    if TaskStatus::parse(raw).is_none() {
                        return Err(AppError::new(validation_error("Validation error"), rid));
                    }
                }
                list
            }
        }
    };
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_cross_project_caller_session(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let deleted = state
        .storage
        .clear_tasks_atomic(&ch.room_id, &ch.id, &targets, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({ "clearedCount": deleted })).into_response())
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/channel/{channel_id}/task",
            get(list_tasks).post(create_task),
        )
        .route("/channel/{channel_id}/task/clear", post(clear_tasks))
        .route(
            "/channel/{channel_id}/task/by-seq/{seq}",
            get(get_task_by_seq),
        )
        .route(
            "/channel/{channel_id}/task/{task_id}",
            get(get_task).patch(update_task).delete(delete_task),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;

    #[tokio::test]
    async fn concurrent_create_task_assigns_contiguous_seqs_and_clear_tasks_is_atomic() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("tasks.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 8).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "general".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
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
            storage.clone(),
        )
        .unwrap();

        let mut handles = Vec::new();
        for i in 0..12 {
            let st = state.clone();
            handles.push(tokio::spawn(async move {
                create_task(
                    State(st),
                    Path("c1".to_string()),
                    HeaderMap::new(),
                    None,
                    JsonBody(CreateTaskBody {
                        title: format!("task-{i}"),
                        description: None,
                        status: Some(if i % 2 == 0 { "done" } else { "todo" }.to_string()),
                        parent_task_id: None,
                        depends_on_task_ids: Vec::new(),
                        assignee_member_id: None,
                        note: None,
                        source_message_seq: None,
                    }),
                )
                .await
            }));
        }
        for h in handles {
            let resp = h.await.unwrap().expect("create_task must succeed");
            assert_eq!(resp.status(), StatusCode::CREATED);
        }

        let created = storage.list_tasks("r1", "c1").await.unwrap();
        let seqs: Vec<i64> = created.iter().map(|t| t.seq).collect();
        assert_eq!(seqs, (1..=12).collect::<Vec<_>>());

        let resp = clear_tasks(
            State(state.clone()),
            Path("c1".to_string()),
            HeaderMap::new(),
            None,
            axum::body::Bytes::new(),
        )
        .await
        .expect("clear_tasks must succeed");
        assert_eq!(resp.status(), StatusCode::OK);
        let clear_bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let clear_json: serde_json::Value = serde_json::from_slice(&clear_bytes).unwrap();
        assert_eq!(clear_json, json!({ "clearedCount": 6 }));
        let remaining = storage.list_tasks("r1", "c1").await.unwrap();
        assert_eq!(remaining.len(), 6);
        assert!(remaining.iter().all(|t| t.status == TaskStatus::Todo));

        // Verify task events were recorded for create + clear
        let events = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap();
        assert!(events
            .iter()
            .any(|e| e.kind == "task" && e.entity_id == "c1"));

        // Verify delete returns 204 and emits task event
        let del_target = remaining[0].id.clone();
        let del_resp = delete_task(
            State(state.clone()),
            Path(("c1".to_string(), del_target.clone())),
            HeaderMap::new(),
            None,
        )
        .await
        .expect("delete_task must succeed");
        assert_eq!(del_resp.status(), StatusCode::NO_CONTENT);
        let events_after_del = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap();
        assert!(events_after_del
            .iter()
            .any(|e| e.kind == "task" && e.entity_id == del_target));
    }

    #[tokio::test]
    async fn task_update_clear_flags_validation_and_archived_channel_guards() {
        use axum::body::Body;
        use axum::http::Request;
        use conflua_domain::models::{Member, MemberKind, Presence};
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("tasks-guard.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "dev".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: false,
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
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();
        let app = crate::build_app(state);

        let post_task = |body: serde_json::Value| {
            let app = app.clone();
            async move {
                let resp = app
                    .oneshot(
                        Request::builder()
                            .method("POST")
                            .uri("/api/channel/c1/task")
                            .header("content-type", "application/json")
                            .body(Body::from(body.to_string()))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                let st = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (
                    st,
                    serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
                )
            }
        };

        let (st1, t1) = post_task(json!({"title": "Parent"})).await;
        assert_eq!(st1, StatusCode::CREATED);
        let t1_id = t1["id"].as_str().unwrap().to_string();

        let (st2, t2) = post_task(json!({
            "title": "Child",
            "parentTaskId": t1_id,
            "assigneeMemberId": "u1"
        }))
        .await;
        assert_eq!(st2, StatusCode::CREATED);
        let t2_id = t2["id"].as_str().unwrap().to_string();

        // Invalid status on POST and PATCH returns 422 validation_error matching Python FastAPI parity.
        let (st_bad_create, bad_create_body) =
            post_task(json!({"title": "Bad status", "status": "pending"})).await;
        assert_eq!(st_bad_create, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bad_create_body["code"], "validation_error");
        assert_eq!(bad_create_body["error"], "Validation error");

        let bad_status_patch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/channel/c1/task/{t2_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"status": "pending"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_status_patch.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bad_patch_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(bad_status_patch.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(bad_patch_body["code"], "validation_error");
        assert_eq!(bad_patch_body["error"], "Validation error");

        // Validation failures: title=null, clearParent+parentTaskId, clearAssignee+assigneeMemberId, unknown field
        for bad in [
            json!({"title": null}),
            json!({"clearParent": true, "parentTaskId": t1_id}),
            json!({"clearAssignee": true, "assigneeMemberId": "u1"}),
            json!({"unknownExtra": 1}),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("PATCH")
                        .uri(format!("/api/channel/c1/task/{t2_id}"))
                        .header("content-type", "application/json")
                        .body(Body::from(bad.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        // clearParent & clearAssignee succeed
        let clear_patch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/channel/c1/task/{t2_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"clearParent": true, "clearAssignee": true}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(clear_patch.status(), StatusCode::OK);
        let patched: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(clear_patch.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(patched["parentTaskId"].is_null());
        assert!(patched["assigneeMemberId"].is_null());

        // Archive channel -> all 4 task writes rejected with 409 channel_archived
        let mut ch = storage.get_channel("c1").await.unwrap();
        ch.status = ChannelStatus::Archived;
        ch.archived_at = Some(Utc::now());
        storage.update_channel(&ch).await.unwrap();

        let (st_arch_create, body_arch_create) = post_task(json!({"title": "Blocked"})).await;
        assert_eq!(st_arch_create, StatusCode::CONFLICT);
        assert_eq!(body_arch_create["code"], "channel_archived");

        let arch_patch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/channel/c1/task/{t1_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"title": "Nope"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(arch_patch.status(), StatusCode::CONFLICT);

        let arch_del = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/channel/c1/task/{t1_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(arch_del.status(), StatusCode::CONFLICT);

        let arch_clear = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/channel/c1/task/clear")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(arch_clear.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn w4_task_parity_caller_creator_query_validation_blank_norm_dep_dedup_and_null_statuses()
    {
        use axum::body::Body;
        use axum::http::Request;
        use conflua_domain::models::{
            Channel, ChannelStatus, Member, Presence, Room, Session, WorkspaceKind,
        };
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use serde_json::Value;
        use tempfile::tempdir;
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db = dir.path().join("w4_tasks.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
                room_kind: conflua_domain::models::RoomKind::Project,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "general".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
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
            .upsert_session(
                "r1",
                &Session {
                    id: "sess-a1".into(),
                    name: "agent".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: true,
                },
            )
            .await
            .unwrap();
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
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "a1".into(),
                    kind: MemberKind::Agent,
                    session_id: Some("sess-a1".into()),
                    group_id: None,
                    name: "Bot1".into(),
                    initials: "B1".into(),
                    presence: Presence::Available,
                    activity: "idle".into(),
                    activity_source: "codex".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                    hosting_mode: conflua_domain::models::HostingMode::Managed,
                    last_external_seen_at: None,
                },
            )
            .await
            .unwrap();

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();
        let app = crate::build_app(state);

        let send = |method: &str, uri: &str, body: Option<Value>, sess: Option<&str>| {
            let app = app.clone();
            let method = method.to_string();
            let uri = uri.to_string();
            let sess = sess.map(ToOwned::to_owned);
            async move {
                let mut builder = Request::builder().method(method.as_str()).uri(&uri);
                if body.is_some() {
                    builder = builder.header("content-type", "application/json");
                }
                if let Some(s) = sess {
                    builder = builder.header("X-Conflua-Session-Id", s);
                }
                let resp = app
                    .oneshot(
                        builder
                            .body(match body {
                                Some(v) => Body::from(v.to_string()),
                                None => Body::empty(),
                            })
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                let st = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let val = if bytes.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_slice(&bytes).unwrap()
                };
                (st, val)
            }
        };

        // Unknown caller session rejected with 404 session_not_found; malformed rejected with 422 session_id_invalid
        let (st, v) = send("GET", "/api/channel/c1/task", None, Some("sess-nope")).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(v["code"], "session_not_found");

        let (st, v) = send("GET", "/api/channel/c1/task", None, Some("bad session")).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(v["code"], "session_id_invalid");

        // P0-2 + P1-9: joined agent caller sets createdByMemberId = "a1", blank description/note -> null
        let (st, t1) = send(
            "POST",
            "/api/channel/c1/task",
            Some(json!({
                "title": "Base",
                "description": "   ",
                "note": "",
                "status": "done"
            })),
            Some("sess-a1"),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(t1["createdByMemberId"], "a1");
        assert!(t1["description"].is_null());
        assert!(t1["note"].is_null());
        let t1_id = t1["id"].as_str().unwrap().to_string();

        // P1-9: duplicate dependsOnTaskIds deduplicated cleanly, empty assigneeMemberId -> 422 validation_error
        let (st, t2) = send(
            "POST",
            "/api/channel/c1/task",
            Some(json!({
                "title": "Child",
                "depends_on_task_ids": [t1_id, t1_id]
            })),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(t2["createdByMemberId"], "u1");
        assert_eq!(t2["dependsOnTaskIds"], json!([t1_id]));

        let (st, v) = send(
            "POST",
            "/api/channel/c1/task",
            Some(json!({"title": "BadRef", "assigneeMemberId": ""})),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(v["code"], "validation_error");

        // P1-8: invalid status, include_closed, by-seq/0, by-seq/abc -> 422 validation_error
        for bad_uri in [
            "/api/channel/c1/task?status=bogus",
            "/api/channel/c1/task?include_closed=maybe",
            "/api/channel/c1/task/by-seq/0",
            "/api/channel/c1/task/by-seq/abc",
        ] {
            let (st, v) = send("GET", bad_uri, None, None).await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{bad_uri}");
            assert_eq!(v["code"], "validation_error");
        }

        // P1-11: {"statuses": null} -> 422 validation_error (must NOT clear closed tasks!)
        let (st, v) = send(
            "POST",
            "/api/channel/c1/task/clear",
            Some(json!({"statuses": null})),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(v["code"], "validation_error");
        assert_eq!(storage.list_tasks("r1", "c1").await.unwrap().len(), 2);

        // Cross-project task CRUD from a registered session in the built-in direct room.
        let direct_ws = dir.path().join("chats");
        std::fs::create_dir_all(&direct_ws).unwrap();
        let direct_room = storage
            .ensure_default_direct_room(&direct_ws)
            .await
            .unwrap();
        let cross_sid = "sess-global-assistant";
        storage
            .upsert_session(
                &direct_room.id,
                &Session {
                    id: cross_sid.into(),
                    name: "assistant".into(),
                    provider: "codex".into(),
                    runtime: "codex".into(),
                    model: None,
                    reasoning_effort: None,
                    presence: Presence::Available,
                    observed_at: Some(now),
                    can_rename: false,
                },
            )
            .await
            .unwrap();

        let (st, listed) = send("GET", "/api/channel/c1/task", None, Some(cross_sid)).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(listed["tasks"].as_array().unwrap().len(), 2);

        // Cross-project create falls back createdByMemberId to target channel human member "u1"
        let (st, created_cross) = send(
            "POST",
            "/api/channel/c1/task",
            Some(json!({ "title": "Cross-project task" })),
            Some(cross_sid),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        assert_eq!(created_cross["createdByMemberId"], "u1");
        let cross_id = created_cross["id"].as_str().unwrap().to_string();
        let cross_seq = created_cross["seq"].as_i64().unwrap();

        let (st, fetched) = send(
            "GET",
            &format!("/api/channel/c1/task/{cross_id}"),
            None,
            Some(cross_sid),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(fetched["id"], cross_id);

        let (st, by_seq) = send(
            "GET",
            &format!("/api/channel/c1/task/by-seq/{cross_seq}"),
            None,
            Some(cross_sid),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(by_seq["id"], cross_id);

        let (st, updated) = send(
            "PATCH",
            &format!("/api/channel/c1/task/{cross_id}"),
            Some(json!({ "status": "done" })),
            Some(cross_sid),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(updated["status"], "done");

        let (st, _) = send(
            "DELETE",
            &format!("/api/channel/c1/task/{cross_id}"),
            None,
            Some(cross_sid),
        )
        .await;
        assert_eq!(st, StatusCode::NO_CONTENT);

        // Archived target channel remains read-only for cross-project writes (409 channel_archived)
        storage
            .insert_channel(&Channel {
                id: "c_arch".into(),
                room_id: "r1".into(),
                name: "archived".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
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
        let (st, arch_err) = send(
            "POST",
            "/api/channel/c_arch/task",
            Some(json!({ "title": "Should fail" })),
            Some(cross_sid),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(arch_err["code"], "channel_archived");

        let (st, arch_list) = send("GET", "/api/channel/c_arch/task", None, Some(cross_sid)).await;
        assert_eq!(st, StatusCode::OK);
        assert!(arch_list["tasks"].as_array().unwrap().is_empty());

        // Cross-project clear_tasks clears closed tasks on active channel
        let (st, clear_res) = send(
            "POST",
            "/api/channel/c1/task/clear",
            Some(json!({ "statuses": ["done"] })),
            Some(cross_sid),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(clear_res["clearedCount"], 1);
    }
}
