use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Task, TaskStatus};
use conflua_domain::tsid::new_tsid;
use serde::Deserialize;
use serde_json::json;

use crate::error::{deserialize_some, get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
struct ListTasksQuery {
    status: Option<String>,
    assignee_member_id: Option<String>,
    parent_task_id: Option<String>,
    #[serde(default = "default_true")]
    include_closed: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTaskBody {
    title: String,
    description: Option<String>,
    status: Option<String>,
    parent_task_id: Option<String>,
    #[serde(default)]
    depends_on_task_ids: Vec<String>,
    assignee_member_id: Option<String>,
    note: Option<String>,
    source_message_seq: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateTaskBody {
    title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    description: Option<Option<String>>,
    status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    parent_task_id: Option<Option<String>>,
    depends_on_task_ids: Option<Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    assignee_member_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    note: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    source_message_seq: Option<Option<i64>>,
}

#[derive(Debug, Deserialize)]
struct ClearTasksBody {
    #[serde(default)]
    statuses: Vec<String>,
}

async fn list_tasks(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Query(query): Query<ListTasksQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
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
    if let Some(st) = &query.status {
        tasks.retain(|t| t.status.as_str() == st.as_str());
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
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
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
    Path((channel_id, seq)): Path<(String, i64)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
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
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateTaskBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let status = match body.status.as_deref() {
        Some(raw) => TaskStatus::parse(raw).ok_or_else(|| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?,
        None => TaskStatus::Todo,
    };
    let now = Utc::now();
    let mut task = Task {
        id: new_tsid(),
        room_id: ch.room_id,
        channel_id: ch.id,
        seq: 0,
        parent_task_id: body.parent_task_id,
        depends_on_task_ids: body.depends_on_task_ids,
        title: body.title.trim().to_string(),
        description: body.description,
        status: TaskStatus::Todo,
        assignee_member_id: body.assignee_member_id,
        created_by_member_id: None,
        note: body.note,
        source_message_seq: body.source_message_seq,
        created_at: now,
        updated_at: now,
        started_at: None,
        finished_at: None,
    };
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
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateTaskBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let tasks = state
        .storage
        .list_tasks(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut task = tasks.into_iter().find(|t| t.id == task_id).ok_or_else(|| {
        AppError::new(
            DomainError::not_found("task_not_found", "任务不存在"),
            rid.clone(),
        )
    })?;
    let now = Utc::now();
    if let Some(title) = body.title {
        task.title = title.trim().to_string();
    }
    if let Some(desc) = body.description {
        task.description = desc;
    }
    if let Some(parent) = body.parent_task_id {
        task.parent_task_id = parent;
    }
    if let Some(deps) = body.depends_on_task_ids {
        task.depends_on_task_ids = deps;
    }
    if let Some(assignee) = body.assignee_member_id {
        task.assignee_member_id = assignee;
    }
    if let Some(note) = body.note {
        task.note = note;
    }
    if let Some(src_seq) = body.source_message_seq {
        task.source_message_seq = src_seq;
    }
    if let Some(st_raw) = body.status.as_deref() {
        let next = TaskStatus::parse(st_raw).ok_or_else(|| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?;
        task.apply_status_timing(next, now);
    } else {
        task.updated_at = now;
    }
    state
        .storage
        .save_task(&task)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(task).into_response())
}

async fn delete_task(
    State(state): State<AppState>,
    Path((channel_id, task_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    state
        .storage
        .delete_task(&ch.room_id, &ch.id, &task_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({ "id": task_id, "deleted": true })).into_response())
}

async fn clear_tasks(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    raw_body: axum::body::Bytes,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let targets: Vec<String> = if raw_body.trim_ascii().is_empty() {
        vec!["done".to_string(), "cancelled".to_string()]
    } else {
        let parsed: ClearTasksBody = serde_json::from_slice(&raw_body).map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?;
        if parsed.statuses.is_empty() {
            vec!["done".to_string(), "cancelled".to_string()]
        } else {
            parsed.statuses
        }
    };
    let deleted = state
        .storage
        .clear_tasks_atomic(&ch.room_id, &ch.id, &targets, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({ "deletedCount": deleted })).into_response())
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
            State(state),
            Path("c1".to_string()),
            None,
            axum::body::Bytes::new(),
        )
        .await
        .expect("clear_tasks must succeed");
        assert_eq!(resp.status(), StatusCode::OK);
        let remaining = storage.list_tasks("r1", "c1").await.unwrap();
        assert_eq!(remaining.len(), 6);
        assert!(remaining.iter().all(|t| t.status == TaskStatus::Todo));
    }
}
